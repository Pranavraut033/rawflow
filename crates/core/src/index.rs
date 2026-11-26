// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-shoot SQLite index: photos, edits and export state.
//!
//! Export state is derived from two hashes per photo:
//! `edit_hash` (what the photo should look like now) and `exported_hash`
//! (what it looked like when last exported).
//! Left = never exported; Changed = exported but hashes differ; Exported = equal.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

/// Bump when pipeline output changes, so every photo becomes "changed".
pub const PIPELINE_VERSION: u32 = 2;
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
        let id = preset_key.split('@').next().unwrap_or(preset_key);
        edit_hash(
            self.fingerprints.get(id).map_or(preset_key, |f| f.as_str()),
            edit_json,
        )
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

const SELECT: &str = "SELECT id,src_path,cache_path,size,blake3,preset,edit_json,edit_hash,exported_hash,export_path,reason,look_source FROM photos";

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
    })
}

#[cfg(test)]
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
