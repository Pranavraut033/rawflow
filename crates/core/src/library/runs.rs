// SPDX-License-Identifier: GPL-3.0-or-later
//! What backups keep in `library.db` (S13 §3.9-3.11): the run log (`backup_runs`), one photo's edit as the JSON a
//! backup stores, and the per-photo facts a trip's status counts.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::info::{self, PhotoInfo};
use super::steps::{self, NamedStep};
use super::{
    arg, export_state_of, hash_stored, io_err, is_edited, load_doc, state_row, versions, write_doc,
    write_flag, write_rating, write_tx, ExportState, Flag, FolderId, Hash, Library, Origin,
    StateDoc,
};
use crate::backup::{BackupRun, RunFile, RunState};
use crate::edit::EditError;
use crate::presets;
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const SCHEMA: u32 = 1;

/// One photo's edit in a backup: documents as the library stores them, so a restore gives back the same bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditBackup {
    pub schema: u32,
    /// BLAKE3 of the original.
    pub photo: Hash,
    pub name: String,
    pub rating: u8,
    pub flag: Flag,
    pub info: PhotoInfo,
    /// The photo's edit; null = never edited.
    pub doc: Option<String>,
    /// Empty for a photo with only its first version.
    pub versions: Vec<EditVersion>,
    /// The steps a person named, oldest first; absent in backups made before steps had names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<NamedStep>,
}

/// `doc` is null for the open version, whose edit is the photo's `doc`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditVersion {
    pub slot: u32,
    pub name: String,
    pub open: bool,
    pub doc: Option<String>,
}

/// What `restore_edit` did with a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Put {
    Applied,
    /// The photo has an edit already: nothing written.
    Kept,
    /// The backup holds nothing the photo does not have.
    Nothing,
    /// The library does not know the photo.
    NoPhoto,
}

/// A photo as a trip's status counts it.
pub(crate) struct PhotoNow {
    pub flag: Flag,
    pub edited: bool,
    /// Edited by the person: the current edit is not an auto look, nor one carried over from v1.
    pub by_hand: bool,
    pub export: ExportState,
}

/// A file an export wrote; `hash` is None for one recorded before file hashes were kept.
pub(crate) struct ExportedFile {
    pub path: PathBuf,
    pub hash: Option<String>,
    pub at: String,
}

fn json<T: Serialize>(v: &T) -> Result<String, EditError> {
    serde_json::to_string(v).map_err(io_err)
}

/// The run log's file list, a persisted format of its own.
#[derive(Serialize, Deserialize)]
struct Files {
    schema: u32,
    files: Vec<RunFile>,
}

const RUN_COLS: &str =
    "id, at, trip, folder, dest, exports_dest, parts, raws, videos, edits, exports, bytes, failed,
   damaged, verified_at, state";

fn run_row(r: &Row) -> rusqlite::Result<BackupRun> {
    fn read<T: serde::de::DeserializeOwned>(i: usize, s: String) -> rusqlite::Result<T> {
        serde_json::from_str(&s).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
        })
    }
    let dest = |i: usize| {
        r.get::<_, Option<String>>(i)?
            .map(|s| read(i, s))
            .transpose()
    };
    let n = |i: usize| r.get::<_, i64>(i).map(|n| n.max(0) as u64);
    Ok(BackupRun {
        id: r.get(0)?,
        at: r.get(1)?,
        trip: r.get(2)?,
        folder: r.get::<_, Option<String>>(3)?.map(Into::into),
        dest: dest(4)?,
        exports_dest: dest(5)?,
        parts: read(6, r.get(6)?)?,
        raws: n(7)?,
        videos: n(8)?,
        edits: n(9)?,
        exports: n(10)?,
        bytes: n(11)?,
        failed: n(12)?,
        damaged: n(13)?,
        verified_at: r.get(14)?,
        state: read(15, r.get(15)?)?,
        connected: None,
    })
}

impl Library {
    /// Writes a run (its `id` is ignored) and returns the new id.
    pub(crate) fn insert_run(&self, r: &BackupRun, files: Vec<RunFile>) -> Result<i64, EditError> {
        let dest = |d: &Option<crate::backup::Dest>| d.as_ref().map(json).transpose();
        let (dest, exports_dest) = (dest(&r.dest)?, dest(&r.exports_dest)?);
        let files = json(&Files {
            schema: SCHEMA,
            files,
        })?;
        let (parts, state) = (json(&r.parts)?, json(&r.state)?);
        let folder = r.folder.as_ref().map(|f| f.to_string_lossy());
        self.with(|c| {
            c.execute(
                "INSERT INTO backup_runs(at, trip, folder, dest, exports_dest, parts, files, raws, videos, edits, exports,
                   bytes, failed, damaged, verified_at, state)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    r.at,
                    r.trip,
                    folder,
                    dest,
                    exports_dest,
                    parts,
                    files,
                    r.raws as i64,
                    r.videos as i64,
                    r.edits as i64,
                    r.exports as i64,
                    r.bytes as i64,
                    r.failed as i64,
                    r.damaged as i64,
                    r.verified_at,
                    state
                ],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    /// Every run, newest first.
    pub(crate) fn runs(&self) -> Result<Vec<BackupRun>, EditError> {
        self.with(|c| {
            Ok(c.prepare(&format!(
                "SELECT {RUN_COLS} FROM backup_runs ORDER BY id DESC"
            ))?
            .query_map([], run_row)?
            .collect::<Result<_, _>>()?)
        })
    }

    /// `runs` with the files of each.
    pub(crate) fn runs_with_files(&self) -> Result<Vec<(BackupRun, Vec<RunFile>)>, EditError> {
        self.runs()?
            .into_iter()
            .map(|r| self.with_files(r))
            .collect()
    }

    pub(crate) fn run(&self, id: i64) -> Result<(BackupRun, Vec<RunFile>), EditError> {
        let run = self.runs()?.into_iter().find(|r| r.id == id);
        self.with_files(run.ok_or_else(|| arg("run", "there is no such backup"))?)
    }

    fn with_files(&self, run: BackupRun) -> Result<(BackupRun, Vec<RunFile>), EditError> {
        let text: String = self.with(|c| {
            let sql = "SELECT files FROM backup_runs WHERE id = ?1";
            Ok(c.query_row(sql, [run.id], |r| r.get(0))?)
        })?;
        let files: Files = serde_json::from_str(&text).map_err(io_err)?;
        if files.schema != SCHEMA {
            return Err(arg("run", "this backup was written by a newer rawflow"));
        }
        Ok((run, files.files))
    }

    /// A check's outcome, with what it found of each file; `verified_at` None keeps the earlier time.
    pub(crate) fn set_run_state(
        &self,
        id: i64,
        state: RunState,
        damaged: u64,
        verified_at: Option<&str>,
        files: Vec<RunFile>,
    ) -> Result<(), EditError> {
        let state = json(&state)?;
        let files = json(&Files {
            schema: SCHEMA,
            files,
        })?;
        self.with(|c| {
            c.execute(
                "UPDATE backup_runs SET state = ?2, damaged = ?3, verified_at = COALESCE(?4, verified_at), files = ?5
                 WHERE id = ?1",
                params![id, state, damaged as i64, verified_at, files],
            )?;
            Ok(())
        })
    }

    /// The runs of trip `from` belong to `to` now (rename, merge).
    pub(crate) fn rename_runs(&self, from: &str, to: &str) -> Result<(), EditError> {
        self.with(|c| {
            c.execute(
                "UPDATE backup_runs SET trip = ?2 WHERE trip = ?1 AND folder IS NULL",
                [from, to],
            )?;
            Ok(())
        })
    }

    /// Every hashed photo's flag, edit and export state, read in one go. An automatic look has its reason as the step's
    /// label; an Auto without one corrected the photo because the person asked for it, so it counts as by hand.
    pub(crate) fn photos_now(&self) -> Result<HashMap<Hash, PhotoNow>, EditError> {
        type State = (Hash, Option<String>, String, bool);
        let (rows, exports) = self.with(|c| {
            let rows = c
                .prepare(
                    "SELECT s.hash, s.doc_json, s.flag,
                       COALESCE((h.origin = 'auto' AND h.label IS NOT NULL) OR (h.origin = 'migrate' AND s.look_source = 'auto'), 0) FROM state s
                     LEFT JOIN history h ON h.hash = s.hash AND h.seq = s.cursor",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<Result<Vec<State>, _>>()?;
            let mut exports: HashMap<Hash, Vec<(Option<String>, bool)>> = HashMap::new();
            let mut st = c.prepare(
                "SELECT hash, edit_hash, state = 'done' FROM exports WHERE slot IS NULL",
            )?;
            for row in st.query_map([], |r| Ok((r.get::<_, Hash>(0)?, r.get(1)?, r.get(2)?)))? {
                let (h, edit, done) = row?;
                exports.entry(h).or_default().push((edit, done));
            }
            Ok((rows, exports))
        })?;
        let fps = presets::fingerprints_cached();
        Ok(rows
            .into_iter()
            .map(|(hash, doc, flag, auto)| {
                let edited = is_edited(&doc);
                let exp = exports.get(&hash).map_or(&[][..], Vec::as_slice);
                let now = PhotoNow {
                    flag: Flag::from_db(&flag),
                    edited,
                    by_hand: edited && !auto,
                    export: export_state_of(exp, hash_stored(&doc, &fps)),
                };
                (hash, now)
            })
            .collect())
    }

    /// The photos of a library folder: hash and path.
    pub(crate) fn folder_photos(&self, id: FolderId) -> Result<Vec<(Hash, PathBuf)>, EditError> {
        self.with(|c| {
            Ok(c.prepare("SELECT hash, MIN(path) FROM paths WHERE folder_id = ?1 AND present = 1 GROUP BY hash")?
                .query_map([id], |r| {
                    Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
                })?
                .collect::<Result<_, _>>()?)
        })
    }

    /// Files of a library folder that wait to be hashed and are not counted by `folder_photos`; one that failed
    /// three times does not count.
    pub(crate) fn folder_pending(&self, id: FolderId) -> Result<u64, EditError> {
        self.with(|c| {
            let sql = "SELECT COUNT(*) FROM pending_files WHERE folder_id = ?1 AND fail_count < 3
                         AND path NOT IN (SELECT path FROM paths WHERE present = 1)";
            Ok(c.query_row(sql, [id], |r| r.get::<_, i64>(0))? as u64)
        })
    }

    /// Every finished export the library recorded, by photo.
    pub(crate) fn exported_files(&self) -> Result<HashMap<Hash, Vec<ExportedFile>>, EditError> {
        self.with(|c| {
            let mut out: HashMap<Hash, Vec<ExportedFile>> = HashMap::new();
            let mut st = c.prepare(
                "SELECT hash, path, file_hash, exported_at FROM exports WHERE state = 'done' ORDER BY hash, path",
            )?;
            for row in st.query_map([], |r| {
                let f = ExportedFile {
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    hash: r.get(2)?,
                    at: r.get(3)?,
                };
                Ok((r.get::<_, Hash>(0)?, f))
            })? {
                let (h, f) = row?;
                out.entry(h).or_default().push(f);
            }
            Ok(out)
        })
    }

    /// The backup JSON of each photo `(hash, file name)` that has an edit, a rating, a flag or info.
    pub(crate) fn edit_backups(
        &self,
        photos: &[(Hash, String)],
    ) -> Result<Vec<(Hash, String, String)>, EditError> {
        self.with(|c| {
            let mut out = Vec::new();
            for (hash, name) in photos {
                let st = match state_row(c, hash) {
                    Err(EditError::PhotoUnknown { .. }) => continue,
                    st => st?,
                };
                let b = EditBackup {
                    schema: SCHEMA,
                    photo: hash.clone(),
                    name: name.clone(),
                    rating: st.rating,
                    flag: st.flag,
                    info: info::stored(c, hash)?,
                    doc: st.doc_json,
                    versions: versions::backed_up(c, hash)?,
                    named: steps::named(c, hash)?,
                };
                let untouched = !is_edited(&b.doc)
                    && b.versions.is_empty()
                    && b.named.is_empty()
                    && b.rating == 0
                    && b.flag == Flag::None
                    && b.info == PhotoInfo::default();
                if !untouched {
                    out.push((hash.clone(), name.clone(), json(&b)?));
                }
            }
            Ok(out)
        })
    }

    /// The photo is in the library with an edit or versions of its own, which a restore keeps.
    pub(crate) fn has_edit(&self, hash: &str) -> Result<bool, EditError> {
        self.with(|c| match state_row(c, hash) {
            Err(EditError::PhotoUnknown { .. }) => Ok(false),
            Err(e) => Err(e),
            Ok(st) => Ok(is_edited(&st.doc_json) || !versions::backed_up(c, hash)?.is_empty()),
        })
    }

    /// Puts a backed-up edit on a photo that has none, in one transaction. A rating, flag or info the photo already
    /// has stays too, and so do its named steps.
    pub(crate) fn restore_edit(&self, b: &EditBackup) -> Result<Put, EditError> {
        if b.schema != SCHEMA {
            return Err(arg("edit", "this backup was written by a newer rawflow"));
        }
        if b.rating > 5 {
            return Err(arg("rating", "must be 0 to 5"));
        }
        let doc = match load_doc(&b.doc) {
            StateDoc::Current(d) => d,
            StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v }),
            StateDoc::Unreadable { .. } => return Err(EditError::DocParse),
        };
        doc.validate()?;
        let (hash, device) = (b.photo.as_str(), self.device.as_str());
        self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            if is_edited(&st.doc_json) || !versions::backed_up(&tx, hash)?.is_empty() {
                return Ok(Put::Kept);
            }
            versions::put_back(&tx, hash, &b.versions)?;
            let none = crate::edit::implicit();
            let origin = Origin::Restore;
            let wrote = write_doc(&tx, device, hash, &st, &none, &doc, origin, None)?;
            let mut changed = wrote.is_some() || !b.versions.is_empty();
            if st.rating == 0 && b.rating > 0 {
                write_rating(&tx, device, hash, b.rating)?;
                changed = true;
            }
            if st.flag == Flag::None && b.flag != Flag::None {
                write_flag(&tx, device, hash, b.flag)?;
                changed = true;
            }
            let empty = PhotoInfo::default();
            if b.info != empty && info::stored(&tx, hash)? == empty {
                info::write(&tx, hash, &b.info)?;
                changed = true;
            }
            // after the edit, which takes its `seq` from the row read above
            changed |= steps::put_named(&tx, device, hash, &b.named)?;
            tx.commit()?;
            Ok(if changed { Put::Applied } else { Put::Nothing })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn s15_h6_a_backup_keeps_named_steps() {
        let root = std::env::temp_dir().join(format!("rawflow-named-{}", std::process::id()));
        std::fs::create_dir_all(root.join("photos")).unwrap();
        let root = root.canonicalize().unwrap();
        let photo = root.join("photos/a.jpg");
        std::fs::write(&photo, b"a photo").unwrap();
        let open = |n: &str| {
            let lib = Library::open_in(&root.join(n), &root.join(n).join("cache")).unwrap();
            lib.add_folder(&root.join("photos")).unwrap();
            let hash = lib.ensure_hashed(&photo).unwrap();
            (lib, hash)
        };
        let (a, h) = open("a");
        let text = || {
            a.edit_backups(&[(h.clone(), "a.jpg".into())]).unwrap()[0]
                .2
                .clone()
        };
        for v in ["10", "20"] {
            let mut d = crate::edit::implicit();
            d.set("contrast", v).unwrap();
            a.commit(&h, &d, Origin::Edit, None).unwrap();
        }
        // Without names the JSON is what it was before they existed, and that still loads.
        let old = text();
        assert!(!old.contains("named"));
        let b: EditBackup = serde_json::from_str(&old).unwrap();
        assert!(b.named.is_empty());
        assert_eq!(json(&b).unwrap(), old);

        a.name_step(&h, 2, Some("Soft")).unwrap();
        a.snapshot(&h, "Kept").unwrap();
        let mut b: EditBackup = serde_json::from_str(&text()).unwrap();
        // One a person damaged by hand costs neither the edit nor the other names.
        b.named[1].doc = "not json".into();
        let when = b.named[0].at.clone();
        let (new, _) = open("b");
        assert_eq!(new.restore_edit(&b).unwrap(), Put::Applied);
        let rows = new.history_rows(&h).unwrap();
        let soft = rows
            .iter()
            .find(|r| r.name.as_deref() == Some("Soft"))
            .unwrap();
        assert!(soft.kept && soft.blocked.is_none() && soft.created_at == when);
        assert!(rows.iter().any(|r| r.blocked.is_some()));
        assert!(new.go_to_step(&h, soft.seq).unwrap());
        assert!(new
            .step_doc(&h, soft.seq)
            .unwrap()
            .to_canonical_json()
            .contains("10"));

        // A photo with names but no edit: the second restore adds nothing.
        b.doc = None;
        let (bare, _) = open("c");
        assert_eq!(bare.restore_edit(&b).unwrap(), Put::Applied);
        let n = bare.history_rows(&h).unwrap().len();
        assert_eq!(bare.restore_edit(&b).unwrap(), Put::Nothing);
        assert_eq!(bare.history_rows(&h).unwrap().len(), n);
        drop((a, new, bare));
        std::fs::remove_dir_all(&root).unwrap(); // our own temp dir
    }
}
