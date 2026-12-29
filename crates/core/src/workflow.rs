// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing workflow (spec S05 §2.8–2.13, §3.3): paste, batch paste, apply preset, auto on one
//! photo or many. The pure parts (`edit::reset_group`, `origin_label`) live in `edit`; the one
//! transaction of a batch is `Library::commit_batch`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::auto::{self, AutoScope, Catalog, Models, Rules};
use crate::edit::{copy_group, quick_edit, EditDoc, EditError, Group, QuickEdit};
use crate::library::{
    BatchItem, BatchReport, Hash, ItemKey, Library, Origin, PhotoState, Planned, Progress, StateDoc,
};
use crate::preview::Engine;
use crate::render::RenderError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

/// S05 §2.10: the most photos one batch takes.
pub const MAX_TARGETS: usize = 5000;

/// `target` with every field of each group in `groups` taken from `source` (S05 §2.8): an absent
/// source field makes the target field absent; other groups are untouched. No groups: `target`.
pub fn paste(target: &EditDoc, source: &EditDoc, groups: &[Group]) -> EditDoc {
    let mut out = target.clone();
    for g in groups {
        copy_group(&mut out, source, *g);
    }
    out
}

/// The photo's current document, as copy and every edit read it (S05 §2.6): a newer one is
/// `E_DOC_NEWER`, an unreadable one `E_DOC_PARSE`.
pub fn current_doc(lib: &Library, hash: &str) -> Result<EditDoc, EditError> {
    match lib.state(hash)?.document {
        StateDoc::Current(d) => Ok(d),
        StateDoc::Newer { v, .. } => Err(EditError::DocNewer { v }),
        StateDoc::Unreadable { .. } => Err(EditError::DocParse),
    }
}

/// What `auto_one` found: the document the Auto button would commit, with origin `auto` and `reason`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AutoDoc {
    pub doc: EditDoc,
    pub reason: String,
    /// The cursor `seq` the document was computed at (`Some(0)` = no history yet); pass it on to
    /// `BatchItem` to refuse a photo that changed since.
    pub expect_cursor: Option<u64>,
}

/// Why the auto-look of one photo failed: the library's error, or the S02 error of reading the
/// original. Both keep their own stable code and text.
#[derive(Debug, Clone, PartialEq)]
pub enum AutoError {
    Edit(EditError),
    Render(RenderError),
}

impl AutoError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Edit(e) => e.code(),
            Self::Render(e) => e.code(),
        }
    }
}

impl std::fmt::Display for AutoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Edit(e) => e.fmt(f),
            Self::Render(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for AutoError {}

impl From<EditError> for AutoError {
    fn from(e: EditError) -> Self {
        Self::Edit(e)
    }
}

impl From<RenderError> for AutoError {
    fn from(e: RenderError) -> Self {
        Self::Render(e)
    }
}

fn check_targets(targets: &[ItemKey]) -> Result<(), EditError> {
    if (1..=MAX_TARGETS).contains(&targets.len()) {
        Ok(())
    } else {
        Err(EditError::Arg {
            name: "targets".to_string(),
            why: "give 1 to 5000 photos".to_string(),
        })
    }
}

/// The hashes to batch, and the keys skipped with their codes.
pub type Resolved = (Vec<Hash>, Vec<(ItemKey, String)>);

/// The keys with repeats removed, the first of each kept.
fn distinct(keys: &[ItemKey]) -> Vec<&ItemKey> {
    let mut seen = HashSet::new();
    keys.iter().filter(|k| seen.insert(*k)).collect()
}

fn pending_count(keys: &[&ItemKey]) -> u64 {
    keys.iter()
        .filter(|k| matches!(k, ItemKey::Pending(_)))
        .count() as u64
}

/// Duplicates removed (the first stays), pending files hashed (S04): the hashes to batch, and the
/// keys that could not be hashed with `E_FILE_UNREADABLE`; any other error ends the run. One
/// progress step per pending key, each with the constant `total`. A set `cancel` ends the loop
/// early: the caller checks it.
fn resolve(
    lib: &Library,
    keys: &[ItemKey],
    total: u64,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Resolved, EditError> {
    let (mut hashes, mut skipped) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    let mut done = 0;
    for key in distinct(keys) {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        match key {
            ItemKey::Hash(h) => {
                if seen.insert(h.clone()) {
                    hashes.push(h.clone());
                }
            }
            ItemKey::Pending(path) => {
                match lib.ensure_hashed(path) {
                    Ok(h) => {
                        if seen.insert(h.clone()) {
                            hashes.push(h);
                        }
                    }
                    Err(e @ EditError::FileUnreadable { .. }) => {
                        skipped.push((key.clone(), e.code().to_string()));
                    }
                    Err(e) => return Err(e),
                }
                done += 1;
                progress(Progress {
                    done,
                    total,
                    current: Some(path.clone()),
                });
            }
        }
    }
    Ok((hashes, skipped))
}

/// S05 §3.3: `Hash` keys once each (the first stays), `Pending` keys hashed through
/// `Library::ensure_hashed`; a file that cannot be hashed (`E_FILE_UNREADABLE`) is in the second
/// list, any other error ends the call. A `Pending` key whose hash is already in the list collapses
/// onto it.
pub fn resolve_keys(
    lib: &Library,
    keys: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Resolved, EditError> {
    let total = pending_count(&distinct(keys));
    resolve(lib, keys, total, progress, cancel)
}

fn cancelled(skipped: Vec<(ItemKey, String)>) -> BatchReport {
    BatchReport {
        skipped,
        cancelled: true,
        ..Default::default()
    }
}

/// Commit what the transaction reads for `hashes`, then add the keys skipped before it.
fn commit_resolved(
    lib: &Library,
    hashes: &[Hash],
    mut skipped: Vec<(ItemKey, String)>,
    origin: Origin,
    plan: impl Fn(&EditDoc) -> Planned,
) -> Result<BatchReport, EditError> {
    if hashes.is_empty() {
        return Ok(BatchReport {
            skipped,
            ..Default::default()
        });
    }
    let mut rep = lib.commit_batch_with(hashes, origin, plan)?;
    skipped.append(&mut rep.skipped);
    rep.skipped = skipped;
    Ok(rep)
}

/// Paste `groups` of `source` onto every target (S05 §2.9), origin `paste`. `from` is the photo `source` was copied
/// from: History names it.
pub fn paste_batch(
    lib: &Library,
    source: &EditDoc,
    from: Option<&str>,
    groups: &[Group],
    targets: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<BatchReport, EditError> {
    check_targets(targets)?;
    // A photo the library no longer knows only costs the name.
    let from = from
        .and_then(|h| lib.state(h).ok())
        .and_then(|s| Some(s.paths.first()?.file_stem()?.to_string_lossy().into_owned()));
    let plan = |cur: &EditDoc| Planned {
        doc: paste(cur, source, groups),
        reason: from.clone(),
        expect_cursor: None,
    };
    if let [only] = targets {
        return paste_one(lib, only, plan, progress, cancel);
    }
    let (hashes, skipped) = resolve_keys(lib, targets, progress, cancel)?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled(skipped));
    }
    commit_resolved(lib, &hashes, skipped, Origin::Paste, plan)
}

/// Paste to one photo (S05 §2.9): the target is read inside the writing transaction, and a photo
/// that cannot be committed (`E_DOC_NEWER`, `E_DOC_PARSE`, `E_FILE_UNREADABLE`) is the error.
fn paste_one(
    lib: &Library,
    target: &ItemKey,
    plan: impl Fn(&EditDoc) -> Planned,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<BatchReport, EditError> {
    let hash = match target {
        ItemKey::Hash(h) => h.clone(),
        ItemKey::Pending(path) => {
            let h = lib.ensure_hashed(path)?;
            progress(Progress {
                done: 1,
                total: 1,
                current: Some(path.clone()),
            });
            h
        }
    };
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled(Vec::new()));
    }
    let rep = lib.commit_batch_with(std::slice::from_ref(&hash), Origin::Paste, plan)?;
    match rep.skipped.first() {
        Some((_, c)) if c == "E_DOC_NEWER" || c == "E_DOC_PARSE" => {
            // The sheet's error for the document the transaction found.
            Err(current_doc(lib, &hash).err().unwrap_or(EditError::DocParse))
        }
        _ => Ok(rep),
    }
}

/// Set `preset` (`id@version`, installed) and `strength` 1.0 on every target, ops untouched, origin
/// `preset`, reason "<preset name> — chosen by you" (S05 §2.12).
pub fn apply_preset_batch(
    lib: &Library,
    preset_id: &str,
    targets: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<BatchReport, EditError> {
    check_targets(targets)?;
    let catalog = Catalog::load();
    // `Catalog::key` takes an id and ignores the version (S06 §2.4, S06-A9): the stored key is the
    // installed `id@version`; the asked-for reference must still be of the form `id@version`.
    let key = catalog
        .key(preset_id)
        .ok()
        .filter(|_| preset_id.contains('@'))
        .ok_or_else(|| EditError::PresetMissing {
            r#ref: preset_id.to_string(),
        })?;
    let id = key.split('@').next().unwrap_or(&key);
    let name = catalog.names().get(id).map_or(id, String::as_str);
    let reason = format!("{name} — chosen by you");
    let (hashes, skipped) = resolve_keys(lib, targets, progress, cancel)?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled(skipped));
    }
    commit_resolved(lib, &hashes, skipped, Origin::Preset, |cur| {
        let mut doc = cur.clone();
        doc.preset = Some(key.clone());
        doc.strength = Some(1.0);
        Planned {
            doc,
            reason: Some(reason.clone()),
            expect_cursor: None,
        }
    })
}

/// The auto-look machinery of a run, loaded once. A model that is absent or will not load means
/// rules only, never an error.
fn load_auto() -> Result<(Catalog, Rules, Models), EditError> {
    let catalog = Catalog::load();
    // SPEC-GAP: a broken rules file has no S05 code; `E_LIBRARY_IO` carries the text.
    let rules = catalog.rules().map_err(|e| EditError::LibraryIo {
        cause: format!("auto-look rules: {e}"),
    })?;
    let models = Models::load(false)
        .or_else(|_| Models::load(true))
        .map_err(|e| EditError::LibraryIo { cause: e })?;
    Ok((catalog, rules, models))
}

/// The auto-look of one photo (S05 §2.13): the document the Auto button would commit with origin
/// `auto` and the reason. Writes nothing. A photo that cannot be decoded gives the S02 code, as in
/// `auto_batch`.
pub fn auto_one(lib: &Library, hash: &str) -> Result<AutoDoc, AutoError> {
    let (catalog, rules, mut models) = load_auto()?;
    let (st, cursor) = lib.state_and_cursor(hash)?;
    let c = auto::compute(&st, cursor, &catalog, &rules, &mut models)?;
    Ok(AutoDoc {
        doc: c.doc,
        reason: c.decided.reason,
        expect_cursor: c.expect_cursor,
    })
}

/// The auto-look of every target, each with its own reason (S05 §2.13). The look is computed
/// outside the transaction; a photo changed meanwhile is skipped (`E_BATCH_STALE`). A photo that
/// cannot be decoded is skipped with its S02 code. Progress: the hashing steps, then one per photo.
pub fn auto_batch(
    lib: &Library,
    targets: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<BatchReport, EditError> {
    check_targets(targets)?;
    let (catalog, rules, mut models) = load_auto()?;
    measured_batch(lib, targets, progress, cancel, |hash, st, cursor| {
        let c = auto::compute(st, cursor, &catalog, &rules, &mut models).map_err(|e| e.code())?;
        Ok(BatchItem {
            hash: hash.clone(),
            doc: c.doc,
            reason: Some(c.decided.reason),
            expect_cursor: c.expect_cursor,
        })
    })
}

/// Auto for `scope` on every target (S15 §4), each measured on its own: `auto::fix` for many, in one transaction and one
/// undo (`Library::undo_batch`). Skips, progress and cancel as `auto_batch`; a cancel writes nothing.
pub fn auto_fix_batch(
    lib: &Library,
    scope: AutoScope,
    targets: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<BatchReport, EditError> {
    check_targets(targets)?;
    let engine = Engine::background();
    measured_batch(lib, targets, progress, cancel, |hash, _, _| {
        auto::fix_item(lib, &engine, hash, scope).map_err(|e| e.code())
    })
}

/// The quick sliders on every target (S15 §2 L3), origin `edit`, one undo for all. `replaces` is the `changed` list of the
/// report before it in the same drag: that batch is taken back first, so `q` always counts from the values at the start
/// of the drag and one step is left. An angle is set on one photo only.
pub fn quick_batch(
    lib: &Library,
    q: &QuickEdit,
    targets: &[ItemKey],
    replaces: &[(Hash, u64)],
) -> Result<BatchReport, EditError> {
    check_targets(targets)?;
    q.check()?;
    if q.straighten.is_some() && targets.len() > 1 {
        return Err(EditError::Arg {
            name: "straighten".to_string(),
            why: "an angle belongs to one photo".to_string(),
        });
    }
    let (hashes, skipped) = resolve_keys(lib, targets, &|_| {}, &AtomicBool::new(false))?;
    if hashes.is_empty() {
        return Ok(BatchReport {
            skipped,
            ..Default::default()
        });
    }
    let mut rep = lib.replace_batch_with(replaces, &hashes, Origin::Edit, |cur| Planned {
        // Cannot fail: `q` was checked and `cur` is a document the library accepted.
        doc: quick_edit(cur, q).unwrap_or_else(|_| cur.clone()),
        reason: None,
        expect_cursor: None,
    })?;
    rep.skipped.splice(0..0, skipped);
    Ok(rep)
}

/// One document per target from `compute` (its error is the code of a skip), then one `commit_batch` with origin `auto`.
fn measured_batch(
    lib: &Library,
    targets: &[ItemKey],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
    mut compute: impl FnMut(&Hash, &PhotoState, Option<u64>) -> Result<BatchItem, &'static str>,
) -> Result<BatchReport, EditError> {
    let keys = distinct(targets);
    let pending = pending_count(&keys);
    // One total for the whole run: every pending key, then every distinct key as a photo.
    let total = pending + keys.len() as u64;
    let (hashes, mut skipped) = resolve(lib, targets, total, progress, cancel)?;
    // Keys that fell out (unreadable, or the same photo as an earlier key) count as done.
    let lost = (keys.len() - hashes.len()) as u64;
    let mut items = Vec::new();
    for (n, hash) in hashes.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Ok(cancelled(skipped));
        }
        let mut current = None;
        match lib.state_and_cursor(hash) {
            Ok((st, cursor)) => {
                current = st.paths.first().cloned();
                match compute(hash, &st, cursor) {
                    Ok(item) => items.push(item),
                    Err(code) => skipped.push((ItemKey::Hash(hash.clone()), code.to_string())),
                }
            }
            Err(e @ EditError::PhotoUnknown { .. }) => {
                skipped.push((ItemKey::Hash(hash.clone()), e.code().to_string()));
            }
            Err(e) => return Err(e),
        }
        progress(Progress {
            done: pending + lost + n as u64 + 1,
            total,
            current,
        });
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled(skipped));
    }
    if items.is_empty() {
        return Ok(BatchReport {
            skipped,
            ..Default::default()
        });
    }
    let mut rep = lib.commit_batch(&items, Origin::Auto)?;
    skipped.append(&mut rep.skipped);
    rep.skipped = skipped;
    Ok(rep)
}
