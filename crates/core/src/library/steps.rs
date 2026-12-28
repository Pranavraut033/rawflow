// SPDX-License-Identifier: GPL-3.0-or-later
//! The History list as the apps draw it (S15 §3.7): what each step changed, steps folded per control, named steps, and
//! going to a step. The stored entries and the rules of undo are `library.rs`'s (S01 item 10).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::info::line;
use super::{
    arg, insert_pinned, load_doc, move_cursor, parse_timestamp, readable, state_row, write_tx,
    Library, StateDoc,
};
use crate::edit::describe::{names, Change, Describer, Side};
use crate::edit::{origin_label, EditDoc, EditError, Loaded};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

/// Steps on one control fold into one row while each is at most this long after the one before it.
const FOLD_SECS: i64 = 60;
/// As `Library::snapshot`.
const MAX_NAME: usize = 80;

/// One row of the History list, ready to draw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryRow {
    /// The step a click goes to; for a folded row its newest one.
    pub seq: u64,
    /// For the icon: a panel section (`light`, `wb`, `colour`, `detail`, `effects`, `geometry`, `optics`), or `retouch`,
    /// `masks`, `look`, `auto`, `paste`, `reset`, `version`, `file` (the original, an import, a sync), `several`.
    pub section: String,
    /// "Blacks", "Exposure, Contrast, 2 more", "Auto: Muted Slide 70%", "Pasted from DSC01408", "Original".
    pub title: String,
    /// The value before and after, as the control shows it ("+35", "Daylight", "On"); both or neither.
    pub old: Option<String>,
    pub new: Option<String>,
    /// A second line: Auto's reason, or what a paste changed.
    pub detail: Option<String>,
    /// UTC, `YYYY-MM-DDTHH:MM:SS`, without a zone suffix.
    pub created_at: String,
    /// The photo's edit is this step.
    pub is_current: bool,
    /// Undone: Redo leads here. The next edit removes it, unless it has a name or was made in another version.
    pub is_later: bool,
    /// Kept beside the undo steps (a snapshot, a named step whose neighbours are gone): going there adds a copy.
    pub kept: bool,
    /// The name a person gave the step.
    pub name: Option<String>,
    /// Why the step cannot be opened; None for one that can.
    pub blocked: Option<String>,
    /// The steps this row folds, newest first, itself included; empty when it is one step.
    pub steps: Vec<FoldedStep>,
}

/// One step inside a folded row; its control is the row's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FoldedStep {
    pub seq: u64,
    pub old: Option<String>,
    pub new: Option<String>,
    pub created_at: String,
}

impl From<&HistoryRow> for FoldedStep {
    fn from(r: &HistoryRow) -> Self {
        FoldedStep {
            seq: r.seq,
            old: r.old.clone(),
            new: r.new.clone(),
            created_at: r.created_at.clone(),
        }
    }
}

pub(super) struct Entry {
    pinned: bool,
    text: String,
    pub doc: EditDoc,
}

/// The entry `seq` with its document; `E_HISTORY_UNKNOWN`, `E_DOC_NEWER` or `E_DOC_PARSE`.
pub(super) fn entry(c: &Connection, hash: &str, seq: u64) -> Result<Entry, EditError> {
    let found: Option<(String, bool, String)> = c
        .query_row(
            "SELECT origin, pinned, doc_json FROM history WHERE hash = ?1 AND seq = ?2",
            params![hash, db_seq(seq)?],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (origin, pinned, text) = found.ok_or_else(|| unknown(seq))?;
    let doc = match EditDoc::parse(&text) {
        Ok(Loaded::Current(d)) if origin != "unreadable" => d,
        Ok(Loaded::Newer { v, .. }) => return Err(EditError::DocNewer { v }),
        _ => return Err(EditError::DocParse),
    };
    Ok(Entry { pinned, text, doc })
}

fn unknown(seq: u64) -> EditError {
    EditError::HistoryUnknown {
        seq: i64::try_from(seq).unwrap_or(i64::MAX),
    }
}

fn db_seq(seq: u64) -> Result<i64, EditError> {
    i64::try_from(seq).map_err(|_| unknown(seq))
}

/// Removes the undo steps `which` selects (SQL over `history`; ?1 is the hash, ?2 is `n`). A named one leaves the undo
/// steps too but is kept, pinned like a snapshot, so undo is the same with and without names.
pub(super) fn drop_steps(
    tx: &Transaction,
    hash: &str,
    which: &str,
    n: i64,
) -> Result<(), EditError> {
    for sql in [
        "UPDATE history SET pinned = 1 WHERE name IS NOT NULL AND",
        "DELETE FROM history WHERE",
    ] {
        tx.execute(
            &format!("{sql} hash = ?1 AND pinned = 0 AND ({which})"),
            params![hash, n],
        )?;
    }
    Ok(())
}

/// A named step as a backup stores it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedStep {
    pub name: String,
    /// As `HistoryRow::created_at`.
    pub at: String,
    pub doc: String,
}

/// The photo's named steps and snapshots, oldest first.
pub(super) fn named(c: &Connection, hash: &str) -> Result<Vec<NamedStep>, EditError> {
    let all = stored(c, hash)?.into_iter();
    Ok(all
        .filter_map(|e| {
            Some(NamedStep {
                name: e.name?,
                at: e.created_at,
                doc: e.text,
            })
        })
        .collect())
}

/// Writes backed-up named steps, as snapshots, on a photo that has none. One with values out of range is left out: it
/// must not cost the photo its edit. `true` = something was written.
pub(super) fn put_named(
    tx: &Transaction,
    device: &str,
    hash: &str,
    list: &[NamedStep],
) -> Result<bool, EditError> {
    if list.is_empty() || !named(tx, hash)?.is_empty() {
        return Ok(false);
    }
    let mut wrote = false;
    for s in list {
        if matches!(load_doc(&Some(s.doc.clone())), StateDoc::Current(d) if d.validate().is_err()) {
            continue;
        }
        insert_pinned(tx, hash, &s.doc, "snapshot", Some(&s.name), device)?;
        tx.execute(
            "UPDATE history SET created_at = ?2 WHERE hash = ?1 AND seq = (SELECT MAX(seq) FROM history WHERE hash = ?1)",
            params![hash, s.at],
        )?;
        wrote = true;
    }
    Ok(wrote)
}

struct Stored {
    seq: i64,
    origin: String,
    label: Option<String>,
    created_at: String,
    pinned: bool,
    text: String,
    slot: Option<i64>,
    name: Option<String>,
}

fn stored(c: &Connection, hash: &str) -> Result<Vec<Stored>, EditError> {
    Ok(c.prepare(
        "SELECT seq, origin, label, created_at, pinned, doc_json, slot,
           COALESCE(name, CASE origin WHEN 'snapshot' THEN label END) FROM history WHERE hash = ?1 ORDER BY seq",
    )?
    .query_map([hash], |r| {
        Ok(Stored {
            seq: r.get(0)?,
            origin: r.get(1)?,
            label: r.get(2)?,
            created_at: r.get(3)?,
            pinned: r.get(4)?,
            text: r.get(5)?,
            slot: r.get(6)?,
            name: r.get(7)?,
        })
    })?
    .collect::<Result<_, _>>()?)
}

impl Library {
    /// The open version's steps up to where undo stands, newest first: origin and document. A version made by copying the
    /// open edit goes on with the steps of the one it was copied from.
    pub(crate) fn open_steps(&self, hash: &str) -> Result<Vec<(String, StateDoc)>, EditError> {
        let (cursor, all) = self.with(|c| Ok((state_row(c, hash)?.cursor, stored(c, hash)?)))?;
        let below: Vec<Stored> = all
            .into_iter()
            .rev()
            .filter(|e| !e.pinned && Some(e.seq) <= cursor)
            .collect();
        let mut out = Vec::new();
        let mut slot = below.first().and_then(|e| e.slot);
        for (i, e) in below.iter().enumerate() {
            if e.slot != slot {
                continue;
            }
            out.push((e.origin.clone(), load_doc(&Some(e.text.clone()))));
            let older = below.get(i + 1..).unwrap_or_default();
            if e.origin == "version" && older.iter().all(|o| o.slot != slot) {
                match older.first() {
                    Some(from) if from.text == e.text => slot = from.slot,
                    _ => break,
                }
            }
        }
        Ok(out)
    }
}

/// An Auto reason without the look it starts with, which the title has: "Crowd, people in shadow lifted".
fn why(reason: &str) -> String {
    let s = reason.split_once("% — ").map_or(reason, |(_, w)| w);
    let mut cs = s.chars();
    cs.next()
        .map(|f| f.to_uppercase().chain(cs).collect())
        .unwrap_or_default()
}

/// Section, title and second line of a step that made `changes`; `doc` is its document.
fn words(
    e: &Stored,
    changes: &[Change],
    d: &Describer,
    doc: Option<&EditDoc>,
) -> (&'static str, String, Option<String>) {
    let label = e.label.as_deref();
    let plain = |label| origin_label(&e.origin, label, None, None);
    match e.origin.as_str() {
        "edit" => {
            let mut sections = changes.iter().map(|c| c.section);
            let first = sections.next().unwrap_or("several");
            let one = sections.all(|s| s == first);
            let title = names(changes).unwrap_or_else(|| plain(None));
            (if one { first } else { "several" }, title, None)
        }
        "auto" => {
            let look = changes.iter().any(|c| c.section == "look");
            let title = match doc.and_then(|x| d.look_title(x)).filter(|_| look) {
                Some(t) => format!("Auto: {t}"),
                None => plain(None),
            };
            ("auto", title, label.map(why).or_else(|| names(changes)))
        }
        "preset" => {
            let look = doc.and_then(|x| d.look_title(x));
            let title = origin_label("preset", None, look.as_deref(), None);
            ("look", title, None)
        }
        "paste" => ("paste", plain(label), names(changes)),
        "restore" => ("reset", plain(None), names(changes)),
        "reset" => ("reset", plain(None), None),
        "version" => ("version", plain(label), None),
        "snapshot" => ("file", plain(None), None),
        _ => ("file", plain(label), None),
    }
}

/// Folds `older` into `row` when both are one act on one control; the newest step of a row carries its state, so a
/// named step and the current one always start a row.
fn folds(row: &HistoryRow, older: &HistoryRow) -> bool {
    let at = |r: &HistoryRow| {
        let last = r.steps.last().map_or(&r.created_at, |s| &s.created_at);
        parse_timestamp(last).map(|t| t.0)
    };
    older.name.is_none()
        && !older.is_current
        && matches!((at(row), at(older)), (Some(b), Some(a)) if (0..=FOLD_SECS).contains(&(b - a)))
}

impl Library {
    /// The whole History list, newest first, ready to draw. Every stored entry is in exactly one row.
    pub fn history_rows(&self, hash: &str) -> Result<Vec<HistoryRow>, EditError> {
        let (cursor, all) = self.with(|c| Ok((state_row(c, hash)?.cursor, stored(c, hash)?)))?;
        let d = Describer::new();
        // Each row with what it must share to fold: the control and the version.
        type Key = Option<(String, Option<i64>)>;
        let mut rows: Vec<(HistoryRow, Key)> = Vec::new();
        let mut before: Option<Side> = None;
        for e in all {
            let (doc, blocked) = match load_doc(&Some(e.text.clone())) {
                StateDoc::Current(x) if e.origin != "unreadable" => (Some(x), None),
                StateDoc::Newer { .. } => {
                    (None, Some("Made by a newer rawflow. Update to open it."))
                }
                _ => (
                    None,
                    Some("This step could not be read, so it cannot be opened."),
                ),
            };
            // A kept step is out of the undo steps: what it was made on may be gone, so nothing is compared.
            let mut changes = Vec::new();
            if !e.pinned {
                let now = doc.as_ref().map(Side::new);
                if let (Some(a), Some(b)) = (&before, &now) {
                    changes = d.changes(a, b);
                }
                before = now;
            }
            let (section, title, detail) = words(&e, &changes, &d, doc.as_ref());
            let single = match changes.as_slice() {
                [one] if e.origin == "edit" => Some(one),
                _ => None,
            };
            let row = HistoryRow {
                seq: e.seq.max(0) as u64,
                section: section.to_string(),
                title,
                old: single.and_then(|c| c.old.clone()),
                new: single.and_then(|c| c.new.clone()),
                detail,
                created_at: e.created_at,
                is_current: cursor == Some(e.seq),
                is_later: !e.pinned && cursor.is_some_and(|c| e.seq > c),
                kept: e.pinned,
                name: e.name,
                blocked: blocked.map(str::to_string),
                steps: Vec::new(),
            };
            rows.push((row, single.map(|c| (c.id.clone(), e.slot))));
        }
        let mut out: Vec<(HistoryRow, Key)> = Vec::new();
        for (row, key) in rows.into_iter().rev() {
            match out.last_mut() {
                Some((top, k)) if key.is_some() && *k == key && folds(top, &row) => {
                    if top.steps.is_empty() {
                        top.steps.push((&*top).into());
                    }
                    top.steps.push((&row).into());
                    top.old = row.old;
                }
                _ => out.push((row, key)),
            }
        }
        Ok(out.into_iter().map(|(r, _)| r).collect())
    }

    /// Makes step `seq` the photo's edit by moving the marker, as that many undos or redos would: nothing is added and
    /// later steps stay until the next edit. A `kept` step is not among them and comes back as a copy (`restore`).
    /// `false` = it is the photo's edit already.
    pub fn go_to_step(&self, hash: &str, seq: u64) -> Result<bool, EditError> {
        let at = db_seq(seq)?;
        let moved = self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            readable(&st)?;
            let e = entry(&tx, hash, seq)?;
            if e.pinned {
                return Ok(None);
            }
            if st.cursor == Some(at) {
                return Ok(Some(false));
            }
            move_cursor(&tx, hash, &st, &self.device, at, &e.text)?;
            tx.commit()?;
            Ok(Some(true))
        })?;
        moved.map_or_else(|| self.restore(hash, seq), Ok)
    }

    /// Names step `seq`, 1 to 80 characters, or with None takes its name away. A named step is never pruned. Not an
    /// edit: no revision, and undo passes over it as before. A step kept only for its name stays, without one.
    pub fn name_step(&self, hash: &str, seq: u64, name: Option<&str>) -> Result<(), EditError> {
        let name = name.map(|n| line("name", n, MAX_NAME)).transpose()?;
        if name.as_deref() == Some("") {
            return Err(arg("name", "must be 1 to 80 characters"));
        }
        let at = db_seq(seq)?;
        self.with(|c| {
            let tx = write_tx(c)?;
            state_row(&tx, hash)?;
            // a snapshot's name has always been its label
            let n = tx.execute(
                "UPDATE history SET name = ?3, label = CASE origin WHEN 'snapshot' THEN ?3 ELSE label END
                 WHERE hash = ?1 AND seq = ?2",
                params![hash, at, name],
            )?;
            if n == 0 {
                return Err(unknown(seq));
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The document of step `seq`, to show, copy or apply it. Writes nothing.
    pub fn step_doc(&self, hash: &str, seq: u64) -> Result<EditDoc, EditError> {
        self.with(|c| {
            state_row(c, hash)?;
            Ok(entry(c, hash, seq)?.doc)
        })
    }
}
