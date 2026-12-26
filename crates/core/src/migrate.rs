// SPDX-License-Identifier: GPL-3.0-or-later
//! v1 → library migration (S01 §2.13, §3.6). The v1 per-shoot indexes are never opened in place:
//! each is copied into `library/tmp/` and the copy is read.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{implicit, EditDoc, EditError, Loaded};
use crate::failpoint;
use crate::index::current_hash;
use crate::library::{
    hash_doc, insert_pinned, io_err, load_doc, mtime_ns, now, state_row, write_tx, Flag, Library,
    StateDoc,
};
use crate::presets;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A v1 row, or a whole v1 index (`id` empty), that was not migrated or not read as an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RowNote {
    /// The v1 index file name.
    pub source: String,
    pub id: String,
    pub why: String,
}

/// What one `migrate_v1` run did (S01 §3.6): "Imported edits from `shoots` shoots (`photos`
/// photos). K skipped."
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MigrationReport {
    /// Indexes that gave at least one photo in this run.
    pub shoots: u64,
    /// Rows migrated in this run (`migrations.status = ok`).
    pub photos: u64,
    /// `E_MIGRATE_ROW`: rows (or whole indexes) left for the run after the index next changes.
    pub skipped: Vec<RowNote>,
    /// Migrated rows whose edit did not read; kept as a pinned `unreadable` entry.
    pub unreadable: Vec<RowNote>,
}

fn note(source: &str, id: &str, why: &str) -> RowNote {
    RowNote {
        source: source.to_string(),
        id: id.to_string(),
        why: why.to_string(),
    }
}

/// Size and mtime of an index and its `-wal` (`0, 0` when there is none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stat {
    size: i64,
    mtime_ns: i64,
    wal_size: i64,
    wal_mtime_ns: i64,
}

/// `None` when the index is gone.
fn stat_of(data_dir: &Path, name: &str) -> std::io::Result<Option<Stat>> {
    let m = match std::fs::metadata(data_dir.join(name)) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let (wal_size, wal_mtime_ns) = match std::fs::metadata(data_dir.join(format!("{name}-wal"))) {
        Ok(w) => (w.len() as i64, mtime_ns(&w)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (0, 0),
        Err(e) => return Err(e),
    };
    Ok(Some(Stat {
        size: m.len() as i64,
        mtime_ns: mtime_ns(&m),
        wal_size,
        wal_mtime_ns,
    }))
}

pub(crate) fn run(lib: &Library, dry_run: bool) -> Result<MigrationReport, EditError> {
    let data_dir = lib
        .dir()
        .parent()
        .ok_or_else(|| io_err("the library folder has no parent folder"))?;
    let tmp = lib.dir().join("tmp");
    // One migration at a time per library: a second process waits here instead of deleting the
    // copy the first is reading. The lock goes with the process, so a killed run never blocks.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lib.dir().join("migrate.lock"))
        .map_err(io_err)?;
    lock.lock().map_err(io_err)?;
    match std::fs::remove_dir_all(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(e)),
    }
    let mut names: Vec<String> = Vec::new();
    match std::fs::read_dir(data_dir) {
        Ok(rd) => {
            for e in rd.flatten() {
                let path = e.path();
                if e.file_type().is_ok_and(|t| t.is_file())
                    && path.extension().is_some_and(|x| x == "sqlite")
                {
                    names.push(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(e)),
    }
    names.sort();
    let mut rep = MigrationReport::default();
    for name in &names {
        index(lib, data_dir, &tmp, name, dry_run, &mut rep)?;
    }
    Ok(rep)
}

enum Copied {
    Stable,
    /// The index changed while it was copied.
    Changed,
}

fn copy_index(data_dir: &Path, tmp: &Path, name: &str, before: Stat) -> std::io::Result<Copied> {
    std::fs::create_dir_all(tmp)?;
    std::fs::copy(data_dir.join(name), tmp.join(name))?;
    failpoint!("migrate_v1.mid_copy");
    for ext in ["-wal", "-shm"] {
        let file = format!("{name}{ext}");
        match std::fs::copy(data_dir.join(&file), tmp.join(&file)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(if stat_of(data_dir, name)? == Some(before) {
        Copied::Stable
    } else {
        Copied::Changed
    })
}

fn remove_copy(tmp: &Path, name: &str) {
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(tmp.join(format!("{name}{ext}")));
    }
}

fn index(
    lib: &Library,
    data_dir: &Path,
    tmp: &Path,
    name: &str,
    dry_run: bool,
    rep: &mut MigrationReport,
) -> Result<(), EditError> {
    let Some(before) = stat_of(data_dir, name).map_err(io_err)? else {
        return Ok(());
    };
    let known: Option<Stat> = lib.with(|c| {
        Ok(c.query_row(
            "SELECT size, mtime_ns, wal_size, wal_mtime_ns FROM migration_sources WHERE source = ?1",
            [name],
            |r| {
                Ok(Stat {
                    size: r.get(0)?,
                    mtime_ns: r.get(1)?,
                    wal_size: r.get(2)?,
                    wal_mtime_ns: r.get(3)?,
                })
            },
        )
        .optional()?)
    })?;
    if known == Some(before) {
        return Ok(());
    }
    let copied = copy_index(data_dir, tmp, name, before);
    // true = the index was recorded
    let result = match copied {
        Ok(Copied::Stable) => {
            migrate_copy(lib, &tmp.join(name), name, before, dry_run, rep).map(|()| true)
        }
        Ok(Copied::Changed) => Ok(false),
        Err(e) => {
            rep.skipped.push(note(
                name,
                "",
                &format!("the index could not be copied: {e}"),
            ));
            Ok(false)
        }
    };
    remove_copy(tmp, name);
    if result? && !dry_run {
        failpoint!("migrate_v1.after_index");
    }
    Ok(())
}

/// The v1 `photos` columns this migration reads. `reason`, `look_source` and `cull` are absent
/// in P1/P2-era indexes.
struct V1Row {
    id: String,
    src_path: String,
    cache_path: String,
    size: i64,
    blake3: String,
    preset: String,
    edit_json: String,
    exported_hash: Option<String>,
    export_path: Option<String>,
    reason: Option<String>,
    look_source: String,
    cull: String,
}

impl V1Row {
    fn read(r: &rusqlite::Row) -> rusqlite::Result<V1Row> {
        Ok(V1Row {
            id: r.get(0)?,
            src_path: r.get(1)?,
            cache_path: r.get(2)?,
            size: r.get(3)?,
            blake3: r.get(4)?,
            preset: r.get(5)?,
            edit_json: r.get(6)?,
            exported_hash: r.get(7)?,
            export_path: r.get(8)?,
            reason: r.get(9)?,
            look_source: r.get(10)?,
            cull: r.get(11)?,
        })
    }
}

type RowResult = (String, rusqlite::Result<V1Row>);

fn read_rows(copy: &Path) -> rusqlite::Result<Vec<RowResult>> {
    let db = Connection::open(copy)?;
    let cols: HashSet<String> = db
        .prepare("SELECT name FROM pragma_table_info('photos')")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for core in [
        "id",
        "src_path",
        "cache_path",
        "size",
        "blake3",
        "preset",
        "edit_json",
        "edit_hash",
        "exported_hash",
        "export_path",
    ] {
        if !cols.contains(core) {
            return Err(rusqlite::Error::InvalidColumnName(core.to_string()));
        }
    }
    let col = |name: &str, absent: &str| {
        if cols.contains(name) {
            name.to_string()
        } else {
            absent.to_string()
        }
    };
    let sql = format!(
        "SELECT id, src_path, cache_path, size, blake3, preset, edit_json, exported_hash, export_path,
           {}, {}, {} FROM photos ORDER BY id",
        col("reason", "NULL"),
        col("look_source", "'default'"),
        col("cull", "''")
    );
    let mut st = db.prepare(&sql)?;
    let rows = st
        .query_map([], |r| {
            Ok((r.get::<_, String>(0).unwrap_or_default(), V1Row::read(r)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Reads the copy and migrates its rows, then records the index: one library transaction.
fn migrate_copy(
    lib: &Library,
    copy: &Path,
    source: &str,
    before: Stat,
    dry_run: bool,
    rep: &mut MigrationReport,
) -> Result<(), EditError> {
    let rows = read_rows(copy);
    let fps = presets::fingerprints();
    let device = lib.device();
    let local = lib.with(|c| {
        let tx = write_tx(c)?;
        let mut local = MigrationReport::default();
        match rows {
            Err(e) => local
                .skipped
                .push(note(source, "", &format!("the index cannot be read: {e}"))),
            Ok(rows) => {
                for (id, row) in rows {
                    let done: bool = tx
                        .query_row(
                            "SELECT status = 'ok' FROM migrations WHERE source = ?1 AND row_id = ?2",
                            params![source, id],
                            |r| r.get(0),
                        )
                        .optional()?
                        .unwrap_or(false);
                    if done {
                        continue;
                    }
                    match row {
                        Ok(row) => migrate_row(&tx, device, source, &fps, &row, &mut local)?,
                        Err(e) => skip_row(
                            &tx,
                            source,
                            &id,
                            &format!("the row cannot be read: {e}"),
                            &mut local,
                        )?,
                    }
                }
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO migration_sources(source, size, mtime_ns, wal_size, wal_mtime_ns)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                source,
                before.size,
                before.mtime_ns,
                before.wal_size,
                before.wal_mtime_ns
            ],
        )?;
        // a dry run reports what a run would do and writes nothing
        if dry_run {
            tx.rollback()?;
        } else {
            tx.commit()?;
        }
        Ok(local)
    })?;
    if local.photos > 0 {
        rep.shoots += 1;
    }
    rep.photos += local.photos;
    rep.skipped.extend(local.skipped);
    rep.unreadable.extend(local.unreadable);
    Ok(())
}

fn skip_row(
    tx: &Transaction,
    source: &str,
    id: &str,
    why: &str,
    rep: &mut MigrationReport,
) -> Result<(), EditError> {
    tx.execute(
        "INSERT OR REPLACE INTO migrations(source, row_id, hash, status, why) VALUES(?1, ?2, NULL, 'skipped', ?3)",
        params![source, id, why],
    )?;
    rep.skipped.push(note(source, id, why));
    Ok(())
}

/// §3.6: the document of a v1 row, `None` when it does not read (`edit_json` does not parse or
/// validate, or `preset` is not an `id@version`).
fn migrated_doc(preset: &str, edit_json: &str) -> Option<EditDoc> {
    let Ok(Loaded::Current(mut doc)) = EditDoc::parse(edit_json) else {
        return None;
    };
    doc.preset = Some(preset.to_string());
    doc.validate().ok()?;
    Some(doc)
}

fn migrate_row(
    tx: &Transaction,
    device: &str,
    source: &str,
    fps: &HashMap<String, String>,
    row: &V1Row,
    rep: &mut MigrationReport,
) -> Result<(), EditError> {
    let hash = row.blake3.as_str();
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return skip_row(
            tx,
            source,
            &row.id,
            "blake3 is not 64 lower-case hex characters",
            rep,
        );
    }
    let t = now();
    tx.execute(
        "INSERT OR IGNORE INTO photos(hash, size, added_at) VALUES(?1, ?2, ?3)",
        params![hash, row.size.max(0), t],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO state(hash, dev_edit, dev_rating, dev_flag) VALUES(?1, ?2, ?2, ?2)",
        params![hash, device],
    )?;
    for p in [&row.src_path, &row.cache_path] {
        if p.is_empty() {
            continue;
        }
        // as v1 wrote it, and canonical when the file is there (`/var` and `/private/var`)
        let canon = std::fs::canonicalize(p)
            .ok()
            .map(|c| c.to_string_lossy().into_owned());
        for path in std::iter::once(p).chain(canon.as_ref().filter(|c| *c != p)) {
            tx.execute(
                "INSERT OR IGNORE INTO paths(path, hash, present, seen_at) VALUES(?1, ?2, ?3, ?4)",
                params![path, hash, i64::from(Path::new(path).exists()), t],
            )?;
        }
    }
    let st = state_row(tx, hash)?;
    let doc = migrated_doc(&row.preset, &row.edit_json);
    match &doc {
        Some(d) => {
            let canon = d.to_canonical_json();
            let is_implicit = canon == implicit().to_canonical_json();
            // nothing edited, migrated or recorded for this photo yet
            let fresh = st.rev_edit == 0 && st.cursor.is_none() && st.doc_json.is_none();
            if fresh {
                let look = match row.look_source.as_str() {
                    s @ ("auto" | "manual") => s,
                    _ => "default",
                };
                if is_implicit {
                    tx.execute(
                        "UPDATE state SET look_source = ?2, reason = ?3 WHERE hash = ?1",
                        params![hash, look, row.reason],
                    )?;
                } else {
                    let seq = st.next_seq;
                    tx.execute(
                        "INSERT INTO history(hash, seq, doc_json, origin, label, device, rev, doc_hash, pinned, created_at)
                         VALUES(?1, ?2, ?3, 'migrate', NULL, ?4, NULL, NULL, 0, ?5)",
                        params![hash, seq, canon, device, t],
                    )?;
                    tx.execute(
                        "UPDATE state SET doc_json = ?2, cursor = ?3, next_seq = ?4, rev_edit = 1, dev_edit = ?5,
                           vv_edit = json_set(vv_edit, '$.\"' || ?5 || '\"', 1), look_source = ?6, reason = ?7
                         WHERE hash = ?1",
                        params![hash, canon, seq, seq + 1, device, look, row.reason],
                    )?;
                }
            } else if !is_implicit
                && !matches!(load_doc(&st.doc_json), StateDoc::Current(c) if c.to_canonical_json() == canon)
            {
                let shoot = Path::new(source)
                    .file_stem()
                    .map_or(source.to_string(), |s| s.to_string_lossy().into_owned());
                let label: String = shoot.chars().take(80).collect();
                insert_pinned(tx, hash, &canon, "migrate_other", Some(&label), device)?;
            }
        }
        None => {
            let text = serde_json::json!({ "preset": row.preset, "edit_json": row.edit_json });
            insert_pinned(tx, hash, &text.to_string(), "unreadable", None, device)?;
            // the look is carried like any other row's (§3.6)
            if st.rev_edit == 0 && st.cursor.is_none() && st.doc_json.is_none() {
                let look = match row.look_source.as_str() {
                    s @ ("auto" | "manual") => s,
                    _ => "default",
                };
                tx.execute(
                    "UPDATE state SET look_source = ?2, reason = ?3 WHERE hash = ?1",
                    params![hash, look, row.reason],
                )?;
            }
            rep.unreadable.push(note(
                source,
                &row.id,
                "the edit could not be read; it is kept in the photo's history",
            ));
        }
    }
    let flag = match row.cull.as_str() {
        "keep" => Flag::Pick,
        "reject" => Flag::Reject,
        _ => Flag::None,
    };
    if flag != Flag::None && st.flag == Flag::None {
        tx.execute(
            "UPDATE state SET flag = ?2, rev_flag = rev_flag + 1, dev_flag = ?3,
               vv_flag = json_set(vv_flag, '$.\"' || ?3 || '\"', rev_flag + 1) WHERE hash = ?1",
            params![hash, flag.as_db(), device],
        )?;
    }
    if let (Some(exported), Some(path)) = (&row.exported_hash, &row.export_path) {
        if !path.is_empty() {
            // up to date in v1: the v2 hash of the document that was exported. The stored `edit_hash`
            // is not proof: v1 refreshes it only when it opens the shoot, so both can be old and equal.
            let edit_hash = (*exported == current_hash(fps, &row.preset, &row.edit_json))
                .then(|| doc.as_ref().and_then(|d| hash_doc(d, fps)))
                .flatten();
            tx.execute(
                "INSERT OR IGNORE INTO exports(hash, path, edit_hash, exported_at, state) VALUES(?1, ?2, ?3, ?4, 'done')",
                params![hash, path, edit_hash, t],
            )?;
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO migrations(source, row_id, hash, status, why) VALUES(?1, ?2, ?3, 'ok', NULL)",
        params![source, row.id, hash],
    )?;
    rep.photos += 1;
    Ok(())
}
