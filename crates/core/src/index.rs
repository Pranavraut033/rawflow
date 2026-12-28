// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-shoot SQLite index: photos, edits and export state.
//!
//! Export state is derived from two hashes per photo:
//! `edit_hash` (what the photo should look like now) and `exported_hash`
//! (what it looked like when last exported).
//! Left = never exported; Changed = exported but hashes differ; Exported = equal.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Bump when pipeline output changes, so every photo becomes "changed".
pub const PIPELINE_VERSION: u32 = 6; // 6: blown highlights rebuilt, tone limit, `wb_preset` in the render, Catmull-Rom stage 5, linear resize, export sharpening; 5: wavelet `nr`; 4: float stage 5 (one resample), table sRGB/sigmoid; 3: lens distortion correction
pub const DEFAULT_PRESET: &str = "true-natural@1.0.0";

pub struct Index {
    db: Connection,
    /// Preset id → content fingerprint. Hashed instead of the stored `id@version`, so editing a
    /// preset's values or LUT marks its photos "changed" even without a version bump.
    fingerprints: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Photo {
    pub id: String,
    pub src_path: String,
    pub cache_path: String,
    pub size: u64,
    pub blake3: String,
    pub preset: String,
    pub edit_json: String,
    pub edit_hash: String,
    pub exported_hash: Option<String>,
    pub export_path: Option<String>,
    /// Why this look was chosen ("Golden Hour Boost 80% — sunset scene …").
    pub reason: Option<String>,
    /// `default` (never chosen), `auto` (look auto) or `manual` (look set).
    pub look_source: String,
    pub jpg_src: Option<String>,
    pub jpg_size: Option<u64>,
    pub jpg_blake3: Option<String>,
    /// File name of the camera JPG's copy beside `cache_path`; `None` in rows from before other cameras (`<id>.JPG`).
    #[serde(skip)]
    pub jpg_name: Option<String>,
    /// `keep`, `reject` or "" (unflagged). Only a human sets it.
    pub cull: String,
    /// `cull suggest` result as JSON (never changes `cull`).
    pub suggestion: Option<String>,
}

impl Photo {
    /// The trip's copy of the camera JPG.
    pub fn jpg_path(&self) -> PathBuf {
        jpg_path(&self.cache_path, self.jpg_name.as_deref())
    }
}

fn jpg_path(raw: &str, name: Option<&str>) -> PathBuf {
    let raw = Path::new(raw);
    match name {
        Some(n) => raw.with_file_name(n),
        None => raw.with_extension("JPG"),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Backup {
    pub card_path: String,
    pub remote: String,
    pub remote_path: String,
    /// `uploaded` or `verified`.
    pub state: String,
    pub method: Option<String>,
    pub verified_at: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub total: u64,
    pub exported: u64,
    pub left: u64,
    pub changed: u64,
}

pub fn edit_hash(preset: &str, edit_json: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(preset.as_bytes());
    h.update(&[0]);
    h.update(edit_json.as_bytes());
    h.update(&[0]);
    h.update(&PIPELINE_VERSION.to_le_bytes());
    h.finalize().to_hex().to_string()
}

/// The v1 edit hash of a photo today: the preset's fingerprint, or its key when it is not installed.
pub(crate) fn current_hash(
    fingerprints: &std::collections::HashMap<String, String>,
    preset_key: &str,
    edit_json: &str,
) -> String {
    let id = preset_key.split('@').next().unwrap_or(preset_key);
    edit_hash(
        fingerprints.get(id).map_or(preset_key, |f| f.as_str()),
        edit_json,
    )
}

impl Index {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT OR IGNORE INTO meta VALUES('schema_version','1');
             CREATE TABLE IF NOT EXISTS photos(
               id TEXT PRIMARY KEY, src_path TEXT NOT NULL, cache_path TEXT NOT NULL,
               size INTEGER NOT NULL, blake3 TEXT NOT NULL,
               preset TEXT NOT NULL, edit_json TEXT NOT NULL, edit_hash TEXT NOT NULL,
               exported_hash TEXT, exported_at TEXT, export_path TEXT);
             CREATE TABLE IF NOT EXISTS scenes(
               id TEXT NOT NULL, model TEXT NOT NULL, scores TEXT NOT NULL, PRIMARY KEY(id, model));",
        )?;
        // P3 columns, added to P1/P2 indexes in place.
        let cols: Vec<String> = db
            .prepare("SELECT name FROM pragma_table_info('photos')")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if !cols.iter().any(|c| c == "reason") {
            db.execute_batch(
                "ALTER TABLE photos ADD COLUMN reason TEXT;
                 ALTER TABLE photos ADD COLUMN look_source TEXT NOT NULL DEFAULT 'default';",
            )?;
        }
        // P4: camera JPG identity (backed up and freed with its ARW), cull flag + suggestion.
        if !cols.iter().any(|c| c == "cull") {
            db.execute_batch(
                "ALTER TABLE photos ADD COLUMN jpg_src TEXT;
                 ALTER TABLE photos ADD COLUMN jpg_size INTEGER;
                 ALTER TABLE photos ADD COLUMN jpg_blake3 TEXT;
                 ALTER TABLE photos ADD COLUMN cull TEXT NOT NULL DEFAULT '';
                 ALTER TABLE photos ADD COLUMN suggestion TEXT;",
            )?;
        }
        // The camera JPG keeps the extension it has on the card (`.jpg`, `.JPEG`).
        if !cols.iter().any(|c| c == "jpg_name") {
            db.execute_batch("ALTER TABLE photos ADD COLUMN jpg_name TEXT;")?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS videos(
               src_path TEXT PRIMARY KEY, size INTEGER NOT NULL, blake3 TEXT);
             CREATE TABLE IF NOT EXISTS backups(
               card_path TEXT NOT NULL, remote TEXT NOT NULL, remote_path TEXT NOT NULL,
               state TEXT NOT NULL, method TEXT, verified_at TEXT,
               PRIMARY KEY(card_path, remote));",
        )?;
        Ok(Self {
            db,
            fingerprints: Default::default(),
        })
    }

    /// Insert a newly imported photo. Returns false if the id already exists (idempotent re-import).
    pub fn add_photo(
        &self,
        id: &str,
        src: &str,
        cache: &str,
        size: u64,
        hash: &str,
    ) -> rusqlite::Result<bool> {
        let n = self.db.execute(
            "INSERT OR IGNORE INTO photos(id,src_path,cache_path,size,blake3,preset,edit_json,edit_hash)
             VALUES(?1,?2,?3,?4,?5,?6,'{}',?7)",
            params![id, src, cache, size, hash, DEFAULT_PRESET, self.hash_for(DEFAULT_PRESET, "{}")],
        )?;
        Ok(n == 1)
    }

    pub fn get(&self, id: &str) -> rusqlite::Result<Option<Photo>> {
        self.db
            .query_row(&format!("{SELECT} WHERE id=?1"), [id], row_to_photo)
            .optional()
    }

    /// Replace a photo's edit (canonical JSON from the caller). Returns false if no such photo.
    pub fn set_edit(&self, id: &str, edit_json: &str) -> rusqlite::Result<bool> {
        let Some(p) = self.get(id)? else {
            return Ok(false);
        };
        self.db.execute(
            "UPDATE photos SET edit_json=?2, edit_hash=?3 WHERE id=?1",
            params![id, edit_json, self.hash_for(&p.preset, edit_json)],
        )?;
        Ok(true)
    }

    /// Choose a photo's preset (`id@version`), who chose it and why. False if no such photo.
    pub fn set_look(
        &self,
        id: &str,
        preset_key: &str,
        source: &str,
        reason: Option<&str>,
    ) -> rusqlite::Result<bool> {
        let Some(p) = self.get(id)? else {
            return Ok(false);
        };
        self.db.execute(
            "UPDATE photos SET preset=?2, edit_hash=?3, look_source=?4, reason=?5 WHERE id=?1",
            params![
                id,
                preset_key,
                self.hash_for(preset_key, &p.edit_json),
                source,
                reason
            ],
        )?;
        Ok(true)
    }

    /// Cached scene scores (JSON) for a photo under a model id.
    pub fn scene_scores(&self, id: &str, model: &str) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT scores FROM scenes WHERE id=?1 AND model=?2",
                params![id, model],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn put_scene_scores(&self, id: &str, model: &str, scores: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO scenes(id, model, scores) VALUES(?1, ?2, ?3)",
            params![id, model, scores],
        )?;
        Ok(())
    }

    pub fn meta(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
            .optional()
    }

    /// Meta keys starting with `prefix` (e.g. `layout:` → remotes with a card layout backup).
    pub fn meta_keys(&self, prefix: &str) -> rusqlite::Result<Vec<String>> {
        let mut st = self
            .db
            .prepare("SELECT key FROM meta WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key")?;
        let rows = st.query_map([prefix], |r| r.get(0))?;
        rows.collect()
    }

    pub fn del_meta(&self, key: &str) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM meta WHERE key=?1", [key])?;
        Ok(())
    }

    pub fn set_meta(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES(?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    /// Record the camera JPG that pairs with a photo; `name` is its copy's file name in the trip.
    pub fn set_jpg(
        &self,
        id: &str,
        src: &str,
        size: u64,
        hash: &str,
        name: &str,
    ) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE photos SET jpg_src=?2, jpg_size=?3, jpg_blake3=?4, jpg_name=?5 WHERE id=?1",
            params![id, src, size, hash, name],
        )?;
        Ok(())
    }

    /// The card file `from` is known as `to` from now on, with its backup rows and freed note, in one transaction.
    /// Those are keyed by card path, so a path must never stand for two files.
    pub(crate) fn move_card_path(&self, from: &str, to: &str) -> rusqlite::Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for sql in [
            "UPDATE photos SET src_path=?2 WHERE src_path=?1",
            "UPDATE photos SET jpg_src=?2 WHERE jpg_src=?1",
            "UPDATE OR REPLACE videos SET src_path=?2 WHERE src_path=?1",
            "UPDATE OR REPLACE backups SET card_path=?2 WHERE card_path=?1",
            "UPDATE OR REPLACE meta SET key='freed:'||?2 WHERE key='freed:'||?1",
        ] {
            tx.execute(sql, params![from, to])?;
        }
        tx.commit()
    }

    /// Set the human cull flag: `keep`, `reject` or "" (clear). False if no such photo.
    pub fn set_cull(&self, id: &str, flag: &str) -> rusqlite::Result<bool> {
        Ok(self
            .db
            .execute("UPDATE photos SET cull=?2 WHERE id=?1", params![id, flag])?
            == 1)
    }

    pub fn set_suggestion(&self, id: &str, json: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE photos SET suggestion=?2 WHERE id=?1",
            params![id, json],
        )?;
        Ok(())
    }

    /// Note a video seen on the card; keeps an existing hash. A backup hashes the video first, so without a hash a
    /// verified row is of another file that had this path (indexes from before `move_card_path` covered videos).
    pub fn add_video(&self, src: &str, size: u64) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO videos(src_path,size) VALUES(?1,?2)
             ON CONFLICT(src_path) DO UPDATE SET blake3=CASE WHEN size=excluded.size THEN blake3 END, size=excluded.size",
            params![src, size],
        )?;
        self.db.execute(
            "UPDATE backups SET state='unverified', method=NULL, verified_at=NULL WHERE card_path=?1
             AND state='verified' AND (SELECT blake3 FROM videos WHERE src_path=?1) IS NULL",
            [src],
        )?;
        Ok(())
    }

    pub fn set_video_hash(&self, src: &str, hash: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE videos SET blake3=?2 WHERE src_path=?1",
            params![src, hash],
        )?;
        Ok(())
    }

    /// (card path, size, blake3 if hashed)
    pub fn videos(&self) -> rusqlite::Result<Vec<(String, u64, Option<String>)>> {
        let mut st = self
            .db
            .prepare("SELECT src_path,size,blake3 FROM videos ORDER BY src_path")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect()
    }

    /// Backup state of one card file on one remote.
    pub fn set_backup(
        &self,
        card_path: &str,
        remote: &str,
        remote_path: &str,
        state: &str,
        method: Option<&str>,
    ) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO backups(card_path,remote,remote_path,state,method,verified_at)
             VALUES(?1,?2,?3,?4,?5,CASE WHEN ?4='verified' THEN datetime('now') END)
             ON CONFLICT(card_path,remote) DO UPDATE SET remote_path=excluded.remote_path,
               state=excluded.state, method=excluded.method, verified_at=excluded.verified_at",
            params![card_path, remote, remote_path, state, method],
        )?;
        Ok(())
    }

    /// All backup rows: (card path, remote, remote path, state, method, verified_at).
    pub fn backups(&self) -> rusqlite::Result<Vec<Backup>> {
        let mut st = self.db.prepare(
            "SELECT card_path,remote,remote_path,state,method,verified_at FROM backups ORDER BY card_path,remote",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Backup {
                card_path: r.get(0)?,
                remote: r.get(1)?,
                remote_path: r.get(2)?,
                state: r.get(3)?,
                method: r.get(4)?,
                verified_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Recompute stored edit hashes (after a PIPELINE_VERSION bump), so old exports show as changed.
    pub fn rehash(&self) -> rusqlite::Result<()> {
        for p in self.all()? {
            let h = self.hash_for(&p.preset, &p.edit_json);
            if h != p.edit_hash {
                self.db.execute(
                    "UPDATE photos SET edit_hash=?2 WHERE id=?1",
                    params![p.id, h],
                )?;
            }
        }
        Ok(())
    }

    /// Use preset content fingerprints (id → hash) for edit hashes from now on.
    pub fn set_fingerprints(&mut self, fps: std::collections::HashMap<String, String>) {
        self.fingerprints = fps;
    }

    fn hash_for(&self, preset_key: &str, edit_json: &str) -> String {
        current_hash(&self.fingerprints, preset_key, edit_json)
    }

    /// Write the WAL into the main file (before the index file is renamed or deleted; S13 §3.3).
    pub fn checkpoint(&self) -> rusqlite::Result<()> {
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    /// In one transaction: every `photos.cache_path` that starts with `old` starts with `new`
    /// instead, and `meta dir` becomes `dir` (S13 §3.3 rename). Prefixes end with a separator.
    pub fn rewrite_dir(&mut self, old: &str, new: &str, dir: &str) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE photos SET cache_path = ?2 || substr(cache_path, length(?1) + 1)
             WHERE substr(cache_path, 1, length(?1)) = ?1",
            params![old, new],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES('dir', ?1)",
            [dir],
        )?;
        tx.commit()
    }

    /// Copy every per-photo and per-card-file row of the index at `src` into this one, in one
    /// transaction (S13 §3.4 merge): photos (with `cache_path` prefix `old` rewritten to `new`),
    /// scenes, videos, backups and the notes of freed card files (unchanged). Rows already here are kept, so a re-run adds
    /// nothing but the hash of a video that had none here.
    pub fn copy_rows_from(&self, src: &Path, old: &str, new: &str) -> rusqlite::Result<()> {
        // Same schema on both sides: `src` was opened (and so brought up to date) by the caller.
        self.db
            .execute("ATTACH DATABASE ?1 AS src", [src.to_string_lossy()])?;
        let copied = (|| {
            let tx = self.db.unchecked_transaction()?;
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.photos({PHOTO_COLS})
                     SELECT {} FROM src.photos",
                    PHOTO_COLS.replacen(
                        "cache_path",
                        "CASE WHEN substr(cache_path, 1, length(?1)) = ?1
                           THEN ?2 || substr(cache_path, length(?1) + 1) ELSE cache_path END",
                        1
                    )
                ),
                params![old, new],
            )?;
            tx.execute_batch(
                "INSERT OR IGNORE INTO main.scenes(id, model, scores)
                   SELECT id, model, scores FROM src.scenes;
                 INSERT INTO main.videos(src_path, size, blake3)
                   SELECT src_path, size, blake3 FROM src.videos WHERE true
                   ON CONFLICT(src_path) DO UPDATE SET blake3=excluded.blake3
                     WHERE blake3 IS NULL AND size=excluded.size;
                 INSERT OR IGNORE INTO main.backups(card_path, remote, remote_path, state, method, verified_at)
                   SELECT card_path, remote, remote_path, state, method, verified_at FROM src.backups;
                 INSERT OR IGNORE INTO main.meta(key, value)
                   SELECT key, value FROM src.meta WHERE substr(key, 1, 6) = 'freed:';",
            )?;
            tx.commit()
        })();
        let detached = self.db.execute("DETACH DATABASE src", []);
        copied?;
        detached.map(|_| ())
    }

    pub fn all(&self) -> rusqlite::Result<Vec<Photo>> {
        let mut st = self.db.prepare(&format!("{SELECT} ORDER BY id"))?;
        let rows = st.query_map([], row_to_photo)?;
        rows.collect()
    }

    /// Photos needing export: Left + Changed.
    pub fn pending(&self) -> rusqlite::Result<Vec<Photo>> {
        let mut st = self.db.prepare(&format!(
            "{SELECT} WHERE exported_hash IS NULL OR exported_hash != edit_hash ORDER BY id"
        ))?;
        let rows = st.query_map([], row_to_photo)?;
        rows.collect()
    }

    /// Record a finished export with the edit hash that was rendered.
    pub fn mark_exported(&self, id: &str, rendered_hash: &str, out: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE photos SET exported_hash=?2, export_path=?3, exported_at=datetime('now') WHERE id=?1",
            params![id, rendered_hash, out],
        )?;
        Ok(())
    }

    pub fn counts(&self) -> rusqlite::Result<Counts> {
        self.db.query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(exported_hash = edit_hash),0),
                    COALESCE(SUM(exported_hash IS NULL),0),
                    COALESCE(SUM(exported_hash IS NOT NULL AND exported_hash != edit_hash),0)
             FROM photos",
            [],
            |r| {
                Ok(Counts {
                    total: r.get(0)?,
                    exported: r.get(1)?,
                    left: r.get(2)?,
                    changed: r.get(3)?,
                })
            },
        )
    }
}

/// Every column of `photos`, for copying rows between indexes.
const PHOTO_COLS: &str = "id, src_path, cache_path, size, blake3, preset, edit_json, edit_hash, exported_hash, exported_at, export_path, reason, look_source, jpg_src, jpg_size, jpg_blake3, cull, suggestion, jpg_name";

/// `path` percent-encoded for a `file:` URI (spaces in "Application Support", `?`, `#`, `%`).
fn uri_path(path: &Path) -> String {
    path.to_string_lossy()
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// What `peek` reads from an index without writing anything.
#[derive(Debug, Default)]
pub struct Peek {
    /// `(card path, size)` of every photo, video and camera JPG: the photos first, in `ids` order.
    pub files: Vec<(String, u64)>,
    /// The BLAKE3 of each `files` entry (a video's is `None` until a backup hashed it).
    pub hashes: Vec<Option<String>>,
    /// Where the copy of each `files` entry should be (`None` for a video, which is never copied).
    pub locals: Vec<Option<PathBuf>>,
    pub ids: Vec<String>,
    pub meta: std::collections::HashMap<String, String>,
}

/// Read an existing index read-only: never creates, migrates or checkpoints it (S13-A2).
/// With no `-wal` file everything is in the main file, so it is opened `immutable` and SQLite
/// makes no `-wal`/`-shm` either; with one (another connection is open) it is read through it.
pub fn peek(path: &Path) -> rusqlite::Result<Peek> {
    use rusqlite::OpenFlags;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let wal = Path::new(&format!("{}-wal", path.display())).exists();
    let db = if wal || !path.exists() {
        Connection::open_with_flags(path, flags)?
    } else {
        let uri = format!("file:{}?immutable=1", uri_path(path));
        Connection::open_with_flags(uri, flags | OpenFlags::SQLITE_OPEN_URI)?
    };
    let mut out = Peek::default();
    let mut st = db.prepare("SELECT key, value FROM meta")?;
    out.meta = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut st = db.prepare("SELECT id, src_path, size, blake3, cache_path FROM photos")?;
    for row in st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get::<_, String>(4)?,
        ))
    })? {
        let (id, src, size, hash, local) = row?;
        out.locals.push(Some(local.into()));
        out.ids.push(id);
        out.files.push((src, size));
        out.hashes.push(Some(hash));
    }
    let has_videos: bool = db.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='videos'",
        [],
        |r| r.get(0),
    )?;
    if has_videos {
        let mut st = db.prepare("SELECT src_path, size, blake3 FROM videos")?;
        for row in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            let (src, size, hash) = row?;
            out.locals.push(None);
            out.files.push((src, size));
            out.hashes.push(hash);
        }
    }
    let has = |col: &str| -> rusqlite::Result<bool> {
        db.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('photos') WHERE name = ?1",
            [col],
            |r| r.get(0),
        )
    };
    if has("jpg_src")? {
        let name = if has("jpg_name")? { "jpg_name" } else { "NULL" };
        let mut st = db.prepare(&format!(
            "SELECT jpg_src, jpg_size, jpg_blake3, cache_path, {name} FROM photos
             WHERE jpg_src IS NOT NULL AND jpg_size IS NOT NULL",
        ))?;
        for row in st.query_map([], |r| {
            let (raw, name): (String, Option<String>) = (r.get(3)?, r.get(4)?);
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                jpg_path(&raw, name.as_deref()),
            ))
        })? {
            let (src, size, hash, local) = row?;
            out.locals.push(Some(local));
            out.files.push((src, size));
            out.hashes.push(hash);
        }
    }
    Ok(out)
}

const SELECT: &str = "SELECT id,src_path,cache_path,size,blake3,preset,edit_json,edit_hash,exported_hash,export_path,reason,look_source,jpg_src,jpg_size,jpg_blake3,cull,suggestion,jpg_name FROM photos";

fn row_to_photo(r: &rusqlite::Row) -> rusqlite::Result<Photo> {
    Ok(Photo {
        id: r.get(0)?,
        src_path: r.get(1)?,
        cache_path: r.get(2)?,
        size: r.get(3)?,
        blake3: r.get(4)?,
        preset: r.get(5)?,
        edit_json: r.get(6)?,
        edit_hash: r.get(7)?,
        exported_hash: r.get(8)?,
        export_path: r.get(9)?,
        reason: r.get(10)?,
        look_source: r.get(11)?,
        jpg_src: r.get(12)?,
        jpg_size: r.get(13)?,
        jpg_blake3: r.get(14)?,
        cull: r.get(15)?,
        suggestion: r.get(16)?,
        jpg_name: r.get(17)?,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // ENGINEERING §2 rule 3: allowed in tests
mod tests {
    use super::*;

    #[test]
    fn preset_content_change_marks_changed() {
        let mut ix = Index::open_in_memory().unwrap();
        ix.set_fingerprints([("true-natural".to_string(), "v1".to_string())].into());
        ix.add_photo("A", "s", "c", 1, "h").unwrap();
        let p = ix.pending().unwrap().remove(0);
        ix.mark_exported(&p.id, &p.edit_hash, "o").unwrap();
        ix.set_fingerprints([("true-natural".to_string(), "v2".to_string())].into());
        ix.rehash().unwrap();
        assert_eq!(ix.counts().unwrap().changed, 1);
    }

    /// The P1 exit check in miniature: export all → 0 left → edit one → 1 changed → 1 to export.
    #[test]
    fn export_state_lifecycle() {
        let ix = Index::open_in_memory().unwrap();
        for i in 0..3 {
            assert!(ix
                .add_photo(&format!("DSC0{i}"), "src", "cache", 1, "h")
                .unwrap());
        }
        assert!(
            !ix.add_photo("DSC00", "src", "cache", 1, "h").unwrap(),
            "re-import is a no-op"
        );
        assert_eq!(
            ix.counts().unwrap(),
            Counts {
                total: 3,
                exported: 0,
                left: 3,
                changed: 0
            }
        );

        for p in ix.pending().unwrap() {
            ix.mark_exported(&p.id, &p.edit_hash, "out.jpg").unwrap();
        }
        assert!(ix.pending().unwrap().is_empty());
        assert_eq!(
            ix.counts().unwrap(),
            Counts {
                total: 3,
                exported: 3,
                left: 0,
                changed: 0
            }
        );

        assert!(ix.set_edit("DSC01", r#"{"exposure_ev":0.3}"#).unwrap());
        assert_eq!(
            ix.counts().unwrap(),
            Counts {
                total: 3,
                exported: 2,
                left: 0,
                changed: 1
            }
        );
        let pending = ix.pending().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "DSC01");

        // Reverting the edit makes it match the export again.
        ix.set_edit("DSC01", "{}").unwrap();
        assert_eq!(ix.counts().unwrap().changed, 0);
        assert!(!ix.set_edit("nope", "{}").unwrap());
    }
}
