// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions (S05 §2.18): up to five named edits of one photo. The open one is the photo's edit (`state.doc_json`);
//! the others keep their document in their `versions` row. A photo without rows was never versioned.
//!
//! Every unpinned history entry carries the slot that was open when it was written. Undo and redo (`move_cursor`)
//! open the slot of the entry they land on; everything else writes into the open version and never moves the marker.
//! A closed version always holds its newest step, wherever the cursor is: undo changes only the version it stops in.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::info::line;
use super::runs::EditVersion;
use super::{
    append_edit, arg, implicit_text, load_doc, readable, state_row, write_doc, write_tx, Append,
    Library, Origin, StateDoc,
};
use crate::edit::{EditDoc, EditError};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

const MAX_VERSIONS: usize = 5;
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PhotoVersion {
    pub slot: u32,
    pub name: String,
}

/// The versions of a photo in tab order; `open` is the slot whose edit is the photo's edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PhotoVersions {
    pub open: u32,
    pub versions: Vec<PhotoVersion>,
}

struct Row {
    slot: u32,
    name: String,
    /// Meaningless for the open version, whose document is in `state`.
    doc_json: Option<String>,
    open: bool,
}

/// The stored rows in tab order; for a never-versioned photo the one it stands for.
fn rows(c: &Connection, hash: &str) -> Result<Vec<Row>, EditError> {
    let mut out = c
        .prepare("SELECT slot, name, doc_json, open FROM versions WHERE hash = ?1 ORDER BY slot")?
        .query_map([hash], |r| {
            Ok(Row {
                slot: r.get(0)?,
                name: r.get(1)?,
                doc_json: r.get(2)?,
                open: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if out.is_empty() {
        out.push(Row {
            slot: 1,
            name: "Version 1".to_string(),
            doc_json: None,
            open: true,
        });
    }
    Ok(out)
}

/// `rows`, with the first row and the slot of the history so far written for a never-versioned photo.
fn rows_for_write(tx: &Transaction, hash: &str) -> Result<Vec<Row>, EditError> {
    state_row(tx, hash)?;
    let new = tx.execute(
        "INSERT INTO versions(hash, slot, name, open) SELECT ?1, 1, 'Version 1', 1
         WHERE NOT EXISTS (SELECT 1 FROM versions WHERE hash = ?1)",
        [hash],
    )?;
    if new > 0 {
        tx.execute("UPDATE history SET slot = 1 WHERE hash = ?1", [hash])?;
    }
    rows(tx, hash)
}

fn find(rows: &[Row], slot: u32) -> Result<&Row, EditError> {
    rows.iter()
        .find(|r| r.slot == slot)
        .ok_or_else(|| arg("slot", "this photo has no such version"))
}

/// The name as stored: trimmed, 1 to 40 characters, not used by another version of the photo.
fn checked_name(rows: &[Row], own: Option<u32>, name: &str) -> Result<String, EditError> {
    let name = line("name", name, MAX_NAME)?;
    if name.is_empty() {
        return Err(arg("name", "must be 1 to 40 characters"));
    }
    if taken(rows, own, &name) {
        return Err(arg("name", "another version of this photo has this name"));
    }
    Ok(name)
}

fn taken(rows: &[Row], own: Option<u32>, name: &str) -> bool {
    let name = name.to_lowercase();
    rows.iter()
        .any(|r| Some(r.slot) != own && r.name.to_lowercase() == name)
}

fn free_name(rows: &[Row]) -> String {
    let mut n = 1;
    loop {
        let name = format!("Version {n}");
        if !taken(rows, None, &name) {
            return name;
        }
        n += 1;
    }
}

fn parsed(raw: &Option<String>) -> Result<EditDoc, EditError> {
    match load_doc(raw) {
        StateDoc::Current(d) => Ok(d),
        StateDoc::Newer { v, .. } => Err(EditError::DocNewer { v }),
        StateDoc::Unreadable { .. } => Err(EditError::DocParse),
    }
}

/// The versions as a backup stores them; empty for a photo with only its unnamed first one.
pub(super) fn backed_up(c: &Connection, hash: &str) -> Result<Vec<EditVersion>, EditError> {
    let rows = rows(c, hash)?;
    if matches!(rows.as_slice(), [one] if one.name == "Version 1") {
        return Ok(Vec::new());
    }
    Ok(rows
        .into_iter()
        .map(|r| EditVersion {
            slot: r.slot,
            name: r.name,
            open: r.open,
            doc: r.doc_json.filter(|_| !r.open),
        })
        .collect())
}

/// Writes backed-up versions for a photo that has none of its own. The open one's edit is the photo's, written next.
pub(super) fn put_back(
    tx: &Transaction,
    hash: &str,
    list: &[EditVersion],
) -> Result<(), EditError> {
    let Some(open) = list.iter().find(|v| v.open) else {
        return match list.is_empty() {
            true => Ok(()),
            false => Err(arg("versions", "none of the backed-up versions is open")),
        };
    };
    if list.len() > MAX_VERSIONS || list.iter().filter(|v| v.open).count() > 1 {
        return Err(arg("versions", "not the versions of one photo"));
    }
    tx.execute("DELETE FROM versions WHERE hash = ?1", [hash])?;
    for v in list {
        parsed(&v.doc)?;
        tx.execute(
            "INSERT INTO versions(hash, slot, name, doc_json, open) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                hash,
                v.slot,
                line("name", &v.name, MAX_NAME)?,
                v.doc,
                v.open
            ],
        )?;
    }
    tx.execute(
        "UPDATE history SET slot = ?2 WHERE hash = ?1",
        params![hash, open.slot],
    )?;
    Ok(())
}

/// Moves the open marker to `slot`; `leaving` is the document the version open until now keeps in its row.
pub(super) fn set_open(
    tx: &Transaction,
    hash: &str,
    slot: u32,
    leaving: &Option<String>,
) -> Result<(), EditError> {
    tx.execute(
        "UPDATE versions SET open = (slot = ?2),
           doc_json = CASE WHEN slot = ?2 THEN NULL WHEN open THEN ?3 ELSE doc_json END
         WHERE hash = ?1",
        params![hash, slot, leaving],
    )?;
    Ok(())
}

/// The document of the open version's newest step, also one that is undone.
pub(super) fn newest_open(tx: &Transaction, hash: &str) -> Result<Option<String>, EditError> {
    Ok(tx
        .query_row(
            "SELECT h.doc_json FROM history h JOIN versions v ON v.hash = h.hash AND v.slot = h.slot AND v.open
             WHERE h.hash = ?1 AND h.pinned = 0 ORDER BY h.seq DESC LIMIT 1",
            [hash],
            |r| r.get(0),
        )
        .optional()?)
}

/// Deletes the open version's undone steps (above `cursor`). The other versions' stay when there is an edit among them
/// (`true`); steps that only opened a version hold nothing of their own and go too.
pub(super) fn drop_undone(tx: &Transaction, hash: &str, cursor: i64) -> Result<bool, EditError> {
    tx.execute(
        "DELETE FROM history WHERE hash = ?1 AND pinned = 0 AND seq > ?2
           AND (slot IS NULL OR slot IS (SELECT slot FROM versions WHERE hash = ?1 AND open))",
        params![hash, cursor],
    )?;
    let edits: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM history WHERE hash = ?1 AND pinned = 0 AND seq > ?2 AND origin != 'version')",
        params![hash, cursor],
        |r| r.get(0),
    )?;
    if !edits {
        tx.execute(
            "DELETE FROM history WHERE hash = ?1 AND pinned = 0 AND seq > ?2",
            params![hash, cursor],
        )?;
    }
    Ok(edits)
}

/// Labels the `version` entry `seq` with the open version's name.
pub(super) fn label_opened(tx: &Transaction, hash: &str, seq: i64) -> Result<(), EditError> {
    tx.execute(
        "UPDATE history SET label = (SELECT name FROM versions WHERE hash = ?1 AND open) WHERE hash = ?1 AND seq = ?2",
        params![hash, seq],
    )?;
    Ok(())
}

/// Opens the version `to` with the document `doc`: always one history step, also when the document is the same,
/// so undo can bring the marker back.
fn open_version(
    tx: &Transaction,
    device: &str,
    hash: &str,
    to: (u32, &str),
    doc: &EditDoc,
) -> Result<(), EditError> {
    let st = state_row(tx, hash)?;
    readable(&st)?;
    let a = Append {
        canon: &doc.to_canonical_json(),
        origin: Origin::Version,
        reason: None,
        prior: st
            .cursor
            .is_none()
            .then(|| st.doc_json.clone().unwrap_or_else(implicit_text)),
    };
    let seq = append_edit(tx, hash, &st, device, &a)?;
    set_open(tx, hash, to.0, &st.doc_json)?;
    tx.execute(
        "UPDATE history SET slot = ?3, label = ?4 WHERE hash = ?1 AND seq = ?2",
        params![hash, seq, to.0, to.1],
    )?;
    Ok(())
}

impl Library {
    /// One implicit open "Version 1" for a photo that was never versioned.
    pub fn versions(&self, hash: &str) -> Result<PhotoVersions, EditError> {
        self.with(|c| {
            state_row(c, hash)?;
            let rows = rows(c, hash)?;
            Ok(PhotoVersions {
                open: rows.iter().find(|r| r.open).map_or(1, |r| r.slot),
                versions: rows
                    .into_iter()
                    .map(|r| PhotoVersion {
                        slot: r.slot,
                        name: r.name,
                    })
                    .collect(),
            })
        })
    }

    /// The versions that are not open, with their documents (export's "every version").
    pub(crate) fn other_versions(
        &self,
        hash: &str,
    ) -> Result<Vec<(PhotoVersion, StateDoc)>, EditError> {
        let rows = self.with(|c| rows(c, hash))?;
        Ok(rows
            .into_iter()
            .filter(|r| !r.open)
            .map(|r| {
                let doc = load_doc(&r.doc_json);
                let v = PhotoVersion {
                    slot: r.slot,
                    name: r.name,
                };
                (v, doc)
            })
            .collect())
    }

    /// Copies the open edit into a new version and opens it. No name: "Version N" with the lowest free N.
    pub fn version_add(&self, hash: &str, name: Option<&str>) -> Result<(), EditError> {
        self.version_new(hash, None, name)
    }

    /// Copies the edit of `slot` into a new version and opens it.
    pub fn version_duplicate(&self, hash: &str, slot: u32) -> Result<(), EditError> {
        self.version_new(hash, Some(slot), None)
    }

    fn version_new(
        &self,
        hash: &str,
        from: Option<u32>,
        name: Option<&str>,
    ) -> Result<(), EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows = rows_for_write(&tx, hash)?;
            let doc = match from.map(|s| find(&rows, s)).transpose()? {
                Some(r) if !r.open => parsed(&r.doc_json)?,
                _ => readable(&state_row(&tx, hash)?)?,
            };
            if rows.len() >= MAX_VERSIONS {
                return Err(EditError::VersionLimit);
            }
            let name = match name {
                Some(n) => checked_name(&rows, None, n)?,
                None => free_name(&rows),
            };
            let slot = rows.last().map_or(1, |r| r.slot) + 1;
            tx.execute(
                "INSERT INTO versions(hash, slot, name, open) VALUES(?1, ?2, ?3, 0)",
                params![hash, slot, name],
            )?;
            open_version(&tx, &self.device, hash, (slot, &name), &doc)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Opens `slot`, one history step. `false` = it is open already, nothing written.
    pub fn version_switch(&self, hash: &str, slot: u32) -> Result<bool, EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows = rows_for_write(&tx, hash)?;
            let to = find(&rows, slot)?;
            if to.open {
                return Ok(false);
            }
            let doc = parsed(&to.doc_json)?;
            open_version(&tx, &self.device, hash, (slot, &to.name), &doc)?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn version_rename(&self, hash: &str, slot: u32, name: &str) -> Result<(), EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows = rows_for_write(&tx, hash)?;
            find(&rows, slot)?;
            let name = checked_name(&rows, Some(slot), name)?;
            tx.execute(
                "UPDATE versions SET name = ?3 WHERE hash = ?1 AND slot = ?2",
                params![hash, slot, name],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Replaces the open version's edit with the one of `from`, one history step (origin `paste`). `false` = they
    /// are equal, nothing written.
    pub fn version_copy_from(&self, hash: &str, from: u32) -> Result<bool, EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows = rows_for_write(&tx, hash)?;
            let from = find(&rows, from)?;
            if from.open {
                return Ok(false);
            }
            let doc = parsed(&from.doc_json)?;
            let st = state_row(&tx, hash)?;
            let current = readable(&st)?;
            let origin = Origin::Paste;
            let wrote = write_doc(&tx, &self.device, hash, &st, &current, &doc, origin, None)?;
            tx.commit()?;
            Ok(wrote.is_some())
        })
    }

    /// Deletes a version with its undo steps, so undo never lands on the edit of a version that is gone (pinned
    /// entries stay). Deleting the open one first opens the next tab, or the previous one when it was the last;
    /// `true` = that happened.
    pub fn version_delete(&self, hash: &str, slot: u32) -> Result<bool, EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows = rows_for_write(&tx, hash)?;
            let gone = find(&rows, slot)?;
            let neighbour = rows
                .iter()
                .find(|r| r.slot > slot)
                .or_else(|| rows.iter().rev().find(|r| r.slot < slot))
                .ok_or(EditError::VersionLast)?;
            if gone.open {
                let doc = parsed(&neighbour.doc_json)?;
                let to = (neighbour.slot, neighbour.name.as_str());
                open_version(&tx, &self.device, hash, to, &doc)?;
            }
            tx.execute(
                "DELETE FROM history WHERE hash = ?1 AND slot = ?2 AND pinned = 0",
                params![hash, slot],
            )?;
            tx.execute(
                "DELETE FROM versions WHERE hash = ?1 AND slot = ?2",
                params![hash, slot],
            )?;
            tx.commit()?;
            Ok(gone.open)
        })
    }
}
