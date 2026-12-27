// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of `library.db` in `<library>/backups` (S04 items 35-38): one a day, one before each restore, and going back
//! to one. Everything but the daily copy works on the library's folder, because a restore matters most when the library
//! does not open.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{implicit_text, new_device_id, now_local, read_version, Library, NEWEST};
use crate::edit::EditError;
use crate::{failpoint, preset, shoot};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const DAILY: &str = "library-0000-00-00.db";
const BEFORE: &str = "library-0000-00-00-000000-before-restore.db";
/// The file a restore gets ready beside `library.db`.
const STAGED: &str = "library.db.restore";
/// Daily copies kept, and how many months before this one keep their newest.
const DAYS: usize = 7;
const MONTHS: i32 = 6;
/// How long a restore waits for other connections, and an open for a restore (as SQLite's busy timeout).
const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CopyKind {
    Daily,
    /// The library as it was just before a restore replaced it; never removed by rawflow.
    BeforeRestore,
}

/// One copy of the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryCopy {
    /// Its file name without `.db`.
    pub id: String,
    pub kind: CopyKind,
    /// Local time: `YYYY-MM-DD`, for a copy made before a restore `YYYY-MM-DDTHH:MM:SS`.
    pub date: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Photos the copy knows; null when it cannot be read.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub photos: Option<u64>,
    /// Photos with an edit.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub edits: Option<u64>,
    /// Why it cannot be restored, when that is already known.
    pub problem: Option<String>,
}

/// What a restore would do: the copy, checked in full, and what the library holds now (null when it cannot be read).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CopyPlan {
    pub copy: LibraryCopy,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub photos_now: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub edits_now: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CopyRestored {
    pub copy: LibraryCopy,
    /// Id of the copy of the library as it was before; restoring it undoes this restore.
    pub kept: Option<String>,
    /// Where the old file went when it was damaged, so that no copy could be made of it.
    pub damaged: Option<PathBuf>,
}

/// A failed step. `Damaged`: the database itself is broken, not the disk or a lock.
enum Fail {
    Damaged(String),
    Edit(EditError),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        match e.sqlite_error_code() {
            Some(DatabaseCorrupt | NotADatabase) => Fail::Damaged(e.to_string()),
            _ => match EditError::from(e) {
                EditError::LibraryIo { cause } => cause.into(),
                e => Fail::Edit(e),
            },
        }
    }
}

impl From<String> for Fail {
    fn from(cause: String) -> Self {
        Fail::Edit(failed(&cause))
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        e.to_string().into()
    }
}

impl From<Fail> for EditError {
    fn from(f: Fail) -> Self {
        match f {
            Fail::Damaged(cause) => failed(&cause),
            Fail::Edit(e) => e,
        }
    }
}

fn failed(cause: &str) -> EditError {
    EditError::LibraryCopy {
        why: format!("The library could not be copied: {cause}"),
    }
}

fn unusable(why: &str) -> EditError {
    EditError::LibraryCopy {
        why: format!("This copy cannot be restored: {why}."),
    }
}

// ---------- names ----------

/// `s` has the shape of `mask`: a digit for each `0`, the rest as it stands.
fn fits(s: &str, mask: &str) -> bool {
    s.len() == mask.len()
        && s.bytes().zip(mask.bytes()).all(|(c, m)| {
            if m == b'0' {
                c.is_ascii_digit()
            } else {
                c == m
            }
        })
}

/// The kind and date of a file of ours; any other name is `None`, and such a file is never listed or removed.
fn parse(name: &str) -> Option<(CopyKind, String)> {
    let day = name.get(8..18)?;
    let (month, of_month) = (day.get(5..7)?, day.get(8..10)?);
    if !("01"..="12").contains(&month) || !("01"..="31").contains(&of_month) {
        return None;
    }
    if fits(name, DAILY) {
        return Some((CopyKind::Daily, day.to_string()));
    }
    if !fits(name, BEFORE) {
        return None;
    }
    let (h, m, s) = (name.get(19..21)?, name.get(21..23)?, name.get(23..25)?);
    Some((CopyKind::BeforeRestore, format!("{day}T{h}:{m}:{s}")))
}

/// The copies' names with kind and date, newest first. A missing folder holds none.
fn names(backups: &Path) -> Result<Vec<(String, CopyKind, String)>, EditError> {
    let files = match std::fs::read_dir(backups) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(&e.to_string())),
    };
    let mut out: Vec<_> = files
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (kind, date) = parse(&name)?;
            Some((name, kind, date))
        })
        .collect();
    out.sort_by(|a, b| b.2.cmp(&a.2));
    Ok(out)
}

/// The days whose daily copy goes: all but the newest `DAYS`, and the newest of each of the `MONTHS` months before
/// `today`'s that those do not cover.
fn outdated(mut days: Vec<String>, today: &str) -> Vec<String> {
    let month = |d: &str| {
        let n = |r| d.get(r).and_then(|s: &str| s.parse::<i32>().ok());
        n(0..4).unwrap_or(0) * 12 + n(5..7).unwrap_or(0)
    };
    days.sort_unstable_by(|a, b| b.cmp(a));
    let old = days.split_off(days.len().min(DAYS));
    let mut covered: HashSet<i32> = days.iter().map(|d| month(d)).collect();
    old.into_iter()
        .filter(|d| month(today) - month(d) > MONTHS || !covered.insert(month(d)))
        .collect()
}

// ---------- files ----------

/// `library.lock`: every open library holds it shared, a restore exclusive, so no connection is left on the file a
/// restore replaces (its later writes would be lost, and its `-wal` would be read as the new file's). The system frees
/// it when a process ends. `None`, for a shared one only: this disk has no locks.
pub(super) fn lock(dir: &Path, exclusive: bool) -> Result<Option<File>, EditError> {
    let until = Instant::now() + WAIT;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("library.lock"));
    let why = match file {
        Err(e) => e,
        Ok(f) => loop {
            let got = if exclusive {
                f.try_lock()
            } else {
                f.try_lock_shared()
            };
            match got {
                Ok(()) => return Ok(Some(f)),
                Err(TryLockError::WouldBlock) if Instant::now() >= until => {
                    return Err(EditError::LibraryBusy)
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
                Err(TryLockError::Error(e)) => break e,
            }
        },
    };
    if exclusive {
        return Err(failed(&why.to_string()));
    }
    log::warn!("the library cannot be locked: {why}");
    Ok(None)
}

fn connect(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    c.busy_timeout(WAIT)?;
    Ok(c)
}

/// Photos known, and photos with an edit.
fn counts(c: &Connection) -> rusqlite::Result<(u64, u64)> {
    c.query_row(
        "SELECT (SELECT COUNT(*) FROM photos), (SELECT COUNT(*) FROM state WHERE doc_json <> ?1)",
        [implicit_text()],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )
}

fn intact(c: &Connection) -> Result<(), Fail> {
    let said: String = c.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if said == "ok" {
        Ok(())
    } else {
        Err(Fail::Damaged(said))
    }
}

/// On the disk itself, with `at` as its modification time.
fn settle(file: &Path, at: SystemTime) -> std::io::Result<()> {
    let f = File::options().write(true).open(file)?;
    f.set_modified(at)?;
    f.sync_all()
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

/// The size of `library.db` with its WAL: a copy needs no more.
fn size_now(dir: &Path) -> u64 {
    ["library.db", "library.db-wal"]
        .iter()
        .filter_map(|n| std::fs::metadata(dir.join(n)).ok())
        .map(|m| m.len())
        .sum()
}

fn check_space(needs: &[(PathBuf, u64)]) -> Result<(), EditError> {
    shoot::check_space(needs).map_err(|e| failed(&e.to_string()))
}

/// A whole, checked copy of `c`'s database beside `to`, under a name `sweep` knows.
fn write_temp(c: &Connection, to: &Path, at: SystemTime) -> Result<PathBuf, Fail> {
    let id = new_device_id();
    let tmp = to.with_extension(format!("db.{}.tmp", id.get(..8).unwrap_or(&id)));
    let made = (|| {
        c.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        intact(&connect(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY)?)?;
        settle(&tmp, at)?;
        Ok(())
    })();
    if made.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    made.map(|()| tmp)
}

/// Removes `library.db.restore` with its side files: SQLite would read those into the next file of that name.
fn unstage(dir: &Path) {
    for end in ["", "-journal", "-wal", "-shm"] {
        let _ = std::fs::remove_file(dir.join(format!("{STAGED}{end}")));
    }
}

/// Removes what a killed copy or restore left. A temp file younger than a day may be another process's, at work.
fn sweep(dir: &Path, backups: &Path) {
    unstage(dir);
    for e in std::fs::read_dir(backups).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = name
            .strip_suffix(".tmp")
            .and_then(|n| n.rsplit_once('.'))
            .is_some_and(|(copy, id)| {
                id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) && parse(copy).is_some()
            });
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
            t.elapsed()
                .is_ok_and(|d| d > Duration::from_secs(24 * 3600))
        });
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    Ok(std::fs::metadata(a)?.len() == std::fs::metadata(b)?.len()
        && shoot::hash_file(a)? == shoot::hash_file(b)?)
}

// ---------- the daily copy ----------

impl Library {
    /// S04 item 35: the first call of a day writes that day's copy. `None`: there is one, nothing changed since the
    /// newest copy, or the library knows no photo.
    pub fn copy_daily(&self) -> Result<Option<LibraryCopy>, EditError> {
        self.copy_daily_on(&now_local("%Y-%m-%d", 0)?)
    }

    /// `copy_daily` with the local day given (`YYYY-MM-DD`).
    pub fn copy_daily_on(&self, today: &str) -> Result<Option<LibraryCopy>, EditError> {
        let (dir, backups) = (self.dir(), self.dir().join("backups"));
        let name = format!("library-{today}.db");
        if parse(&name).is_none() {
            return Err(super::arg("day", "use YYYY-MM-DD"));
        }
        let to = backups.join(&name);
        if to.exists() {
            return Ok(None);
        }
        // Before anything is read: a change made while the copy is written is newer than the copy.
        let start = SystemTime::now();
        let made = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified());
        // A copy from the future was made while the clock was wrong: no change would be newer until then.
        let newest = names(&backups)?
            .into_iter()
            .map(|(name, ..)| backups.join(name))
            .find(|p| made(p).is_ok_and(|t| t <= start));
        if let Some(copied) = newest.as_deref().and_then(|p| made(p).ok()) {
            let changed = ["library.db", "library.db-wal"].iter().any(|n| {
                let file = dir.join(n);
                // an open library has an empty WAL before its first write
                std::fs::metadata(&file).is_ok_and(|m| m.len() > 0)
                    && made(&file).map_or(true, |t| t >= copied)
            });
            if !changed {
                return Ok(None);
            }
        }
        // Its own connection, so the library's stays free meanwhile.
        let c = connect(&dir.join("library.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(Fail::from)?;
        if counts(&c).map_err(Fail::from)?.0 == 0 {
            return Ok(None); // an emptied library must not push out the copies that hold photos
        }
        std::fs::create_dir_all(&backups).map_err(Fail::from)?;
        sweep(dir, &backups);
        check_space(&[(backups.clone(), size_now(dir))])?;
        let tmp = write_temp(&c, &to, start)?;
        failpoint!("library_copy.before_rename", failed("failpoint"));
        if let Some(newest) = newest.filter(|n| same_bytes(n, &tmp).unwrap_or(false)) {
            // Written again with the same contents (a checkpoint, say): the next open need not look.
            let _ = std::fs::remove_file(&tmp);
            settle(&newest, start).map_err(Fail::from)?;
            return Ok(None);
        }
        std::fs::rename(&tmp, &to).map_err(Fail::from)?;
        sync_dir(&backups).map_err(Fail::from)?;
        let days = names(&backups)?
            .into_iter()
            .filter(|n| n.1 == CopyKind::Daily)
            .map(|n| n.2)
            .collect();
        for day in outdated(days, today) {
            if let Err(e) = std::fs::remove_file(backups.join(format!("library-{day}.db"))) {
                log::warn!("an old copy of the library was not removed: {e}");
            }
        }
        Ok(Some(describe(
            &backups,
            name,
            CopyKind::Daily,
            today.into(),
        )))
    }
}

// ---------- list, plan, restore ----------

/// Opens a copy and refuses one that is no library or a newer rawflow's.
fn open_copy(path: &Path) -> Result<Connection, EditError> {
    let damaged = |e: rusqlite::Error| unusable(&format!("it is damaged ({e})"));
    let c = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(damaged)?;
    match read_version(&c, NEWEST) {
        Ok(Some(_)) => Ok(c),
        Ok(None) => Err(unusable("it is not a rawflow library")),
        Err(EditError::LibraryNewer { .. }) => Err(unusable(
            "a newer rawflow made it. Update rawflow to restore it",
        )),
        Err(EditError::LibraryIo { cause }) => Err(unusable(&format!("it is damaged ({cause})"))),
        Err(e) => Err(e),
    }
}

/// The row of the list; a copy that cannot be read keeps its row, with the reason.
fn describe(backups: &Path, name: String, kind: CopyKind, date: String) -> LibraryCopy {
    let path = backups.join(&name);
    let read = open_copy(&path)
        .and_then(|c| counts(&c).map_err(|e| unusable(&format!("it is damaged ({e})"))));
    LibraryCopy {
        id: name.trim_end_matches(".db").to_string(),
        kind,
        date,
        bytes: std::fs::metadata(&path).map_or(0, |m| m.len()),
        photos: read.as_ref().ok().map(|n| n.0),
        edits: read.as_ref().ok().map(|n| n.1),
        problem: read.err().map(|e| e.to_string()),
    }
}

/// The copies of the library in `dir`, newest first.
pub fn copies(dir: &Path) -> Result<Vec<LibraryCopy>, EditError> {
    let backups = dir.join("backups");
    Ok(names(&backups)?
        .into_iter()
        .map(|(name, kind, date)| describe(&backups, name, kind, date))
        .collect())
}

/// The copy `id`, opened and checked in full.
fn checked(dir: &Path, id: &str) -> Result<(PathBuf, LibraryCopy), EditError> {
    let (backups, name) = (dir.join("backups"), format!("{id}.db"));
    let path = backups.join(&name);
    let (kind, date) = parse(&name)
        .filter(|_| path.is_file())
        .ok_or_else(|| super::arg("copy", "there is no such copy of the library"))?;
    if let Err(f) = intact(&open_copy(&path)?) {
        return Err(match f {
            Fail::Damaged(why) => unusable(&format!("it is damaged ({why})")),
            Fail::Edit(e) => e,
        });
    }
    Ok((path, describe(&backups, name, kind, date)))
}

/// What `restore_copy` would do; writes nothing.
pub fn copy_plan(dir: &Path, id: &str) -> Result<CopyPlan, EditError> {
    let (_, copy) = checked(dir, id)?;
    let _lock = lock(dir, false)?;
    let now = connect(&dir.join("library.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|c| counts(&c))
        .ok();
    Ok(CopyPlan {
        copy,
        photos_now: now.map(|n| n.0),
        edits_now: now.map(|n| n.1),
    })
}

/// Copies the current library to `to`, with its WAL folded in. On return no connection holds it and it has no side
/// files. A connection of an older rawflow, which takes no `library.lock`, makes this `E_LIBRARY_BUSY`.
fn keep_current(live: &Path, to: &Path) -> Result<(), Fail> {
    let c = connect(live, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let ask = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0));
    ask("PRAGMA locking_mode=EXCLUSIVE")?;
    if ask("PRAGMA journal_mode=DELETE")? != "delete" {
        return Err(Fail::Edit(EditError::LibraryBusy));
    }
    c.execute_batch("BEGIN EXCLUSIVE; COMMIT")?;
    let tmp = write_temp(&c, to, SystemTime::now())?;
    std::fs::rename(tmp, to)?;
    c.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// A damaged library, or what is left of one: its files go to `backups` as they are, then its side files are removed, so that they are not read
/// as the restored library's.
fn keep_damaged(dir: &Path, to: &Path) -> std::io::Result<()> {
    let side = ["", "-wal", "-journal", "-shm"];
    for end in side {
        let from = dir.join(format!("library.db{end}"));
        if from.exists() && end != "-shm" {
            let kept = PathBuf::from(format!("{}{end}", to.display()));
            std::fs::copy(&from, &kept)?;
            settle(&kept, SystemTime::now())?;
        }
    }
    if let Some(backups) = to.parent() {
        sync_dir(backups)?;
    }
    for end in side.into_iter().skip(1) {
        match std::fs::remove_file(dir.join(format!("library.db{end}"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// The copy as the file that will replace `library.db`. A deleted preset the copy still remembers, but that was
/// installed again since, is forgotten in it: opening it would finish that delete and remove the preset's files.
fn stage(copy: &Path, staged: &Path) -> Result<(), Fail> {
    std::fs::copy(copy, staged)?;
    let c = connect(staged, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let gone: Vec<String> = c
        .prepare("SELECT key FROM tombstones WHERE kind = 'preset' AND deleted = 1")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in gone.iter().filter(|id| preset::installed(id)) {
        c.execute(
            "DELETE FROM tombstones WHERE kind = 'preset' AND key = ?1",
            [id],
        )?;
    }
    intact(&c)?;
    c.close().map_err(|(_, e)| e)?;
    Ok(settle(staged, SystemTime::now())?)
}

/// S04 item 37: the library in `dir` becomes the copy `id`, after a copy of it as it is now. Every `Library` of `dir`
/// must be dropped first (else `E_LIBRARY_BUSY`); the caller opens it again, on an error too. One rename makes the
/// change, so a crash leaves the library as it was or the restored one. No photo is read or written.
pub fn restore_copy(dir: &Path, id: &str) -> Result<CopyRestored, EditError> {
    let (path, copy) = checked(dir, id)?;
    let _lock = lock(dir, true)?;
    let (live, staged, backups) = (
        dir.join("library.db"),
        dir.join(STAGED),
        dir.join("backups"),
    );
    check_space(&[
        (dir.to_path_buf(), copy.bytes),
        (backups.clone(), size_now(dir)),
    ])?;
    unstage(dir);
    let staging = stage(&path, &staged);
    let kept = staging.and_then(|()| keep(dir, &live, &backups));
    let swapped = kept.and_then(|kept| {
        failpoint!("library_restore.before_swap", Fail::from(String::new()));
        std::fs::rename(&staged, &live)?;
        Ok(kept)
    });
    let (kept, damaged) = match swapped {
        Ok(k) => k,
        Err(f) => {
            unstage(dir);
            return Err(f.into());
        }
    };
    failpoint!("library_restore.after_swap");
    // The change is made: what fails from here on is no failed restore.
    if let Err(e) = sync_dir(dir) {
        log::warn!("the library's folder was not synced after a restore: {e}");
    }
    Ok(CopyRestored {
        copy,
        kept,
        damaged,
    })
}

/// The id of the copy made of the current library, or where a damaged one went; neither when there is no library.
fn keep(
    dir: &Path,
    live: &Path,
    backups: &Path,
) -> Result<(Option<String>, Option<PathBuf>), Fail> {
    // One second further on while a restore made in this second has the name.
    let mut later = 0;
    let (id, to) = loop {
        let stamp = now_local("%Y-%m-%d-%H%M%S", later).map_err(Fail::Edit)?;
        let id = format!("library-{stamp}-before-restore");
        let to = backups.join(format!("{id}.db"));
        if !to.exists() {
            break (id, to);
        }
        later += 1;
    };
    let damaged = backups.join(format!("{}.db", id.replace("before-restore", "damaged")));
    if !live.exists() {
        // Removed by hand, say: what its WAL holds is of no use without it, and must not be read as the copy's.
        keep_damaged(dir, &damaged)?;
        return Ok((None, None));
    }
    match keep_current(live, &to) {
        Ok(()) => {
            sync_dir(backups)?;
            Ok((Some(id), None))
        }
        Err(Fail::Damaged(why)) => {
            log::warn!("the library is damaged ({why}); its files are kept as they are");
            keep_damaged(dir, &damaged)?;
            Ok((None, Some(damaged)))
        }
        Err(f) => Err(f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s04_a71_only_its_own_names_are_copies() {
        let daily = parse("library-2026-12-26.db");
        assert_eq!(daily, Some((CopyKind::Daily, "2026-12-26".into())));
        let before = parse("library-2026-12-26-143005-before-restore.db");
        let at = "2026-12-26T14:30:05".to_string();
        assert_eq!(before, Some((CopyKind::BeforeRestore, at)));
        for other in [
            "library-2026-12-26.db.bak",
            "library-2026-12-26 2.db",
            "library-2026-13-01.db",
            "library-2026-1-1.db",
            "library-2026-12-26-mine.db",
            "Library-2026-12-26.db",
            "library-2026-12-26-143005-damaged.db",
            "library.db",
            "../library-2026-12-26.db",
            "käse-äöü-ßß-12-26.db",
            "",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn s04_a70_seven_days_and_one_copy_a_month_for_six_months_stay() {
        // a copy on every day of a leap year's start on, pruned each day as the app does
        let len = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let mut kept: Vec<String> = Vec::new();
        for (m, days) in len.iter().enumerate() {
            for d in 1..=*days {
                let today = format!("2028-{:02}-{d:02}", m + 1);
                kept.push(today.clone());
                let gone = outdated(kept.clone(), &today);
                kept.retain(|k| !gone.contains(k));
            }
        }
        let want = [
            "06-30", "07-31", "08-31", "09-30", "10-31", "11-30", "12-25", "12-26", "12-27",
            "12-28", "12-29", "12-30", "12-31",
        ];
        assert_eq!(kept, want.map(|d| format!("2028-{d}")));
        // seven copies stay however old they are
        let few: Vec<String> = (1..=7).map(|d| format!("2020-01-0{d}")).collect();
        assert!(outdated(few, "2028-12-31").is_empty());
    }
}
