// SPDX-License-Identifier: GPL-3.0-or-later
//! One flow from card to freed card (S13 §3.8-3.9): where a trip stands and its next step, and a backup of its
//! RAWs, edits and exports with one row per trip in the run log.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{backup_all, backup_plan_all, dir_of, io, list, resolve, Trip, TripError};
use crate::backup::{
    self, dest_key, put_files, Added, BackupParts, BackupPlan, BackupRun, CardFile, Dest, Kind,
    Opts, Part, Report, RunFile, RunState, Staging,
};
use crate::freecard;
use crate::index::Index;
use crate::library::{
    now, ExportState, ExportedFile, Flag, FolderId, Hash, Library, PhotoNow, Progress,
};
use crate::shoot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

// ---------- status ----------

/// The step a trip is at: the one primary button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TripStep {
    #[default]
    Cull,
    Edit,
    Export,
    BackUp,
    FreeCard,
    Done,
}

/// The second choice beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TripAlso {
    Edit,
    BackUp,
    OpenExports,
}

/// How many files there are and how many of them, as they are now, have a verified copy in a backup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SavedCount {
    pub files: u64,
    pub saved: u64,
}

impl SavedCount {
    fn all(self) -> bool {
        self.saved == self.files
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripLastRun {
    pub id: i64,
    pub at: String,
    pub state: RunState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripBackup {
    /// RAWs and camera JPEGs of the photos that are not rejects.
    pub raws: SavedCount,
    /// Destinations that hold every one of them.
    pub raw_dests: Vec<Dest>,
    pub videos: SavedCount,
    /// Photos with an edit, a rating, a flag or info.
    pub edits: SavedCount,
    pub exports: SavedCount,
    pub last_run: Option<TripLastRun>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripCard {
    pub present: bool,
    /// Files of this trip still on the card.
    pub on_card: u64,
    /// Of those, the ones a free-card plan would list now.
    pub freeable: u64,
    pub freeable_bytes: u64,
    /// The card was freed of every photo that is not a reject.
    pub freed: bool,
}

/// Where a trip stands (S13 §3.8). The counts below `rejects` are over the photos that are not rejects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripStatus {
    pub name: String,
    /// The trip to pass to the card commands; null for a folder added with "Add folder".
    pub trip: Option<String>,
    pub folder: Option<FolderId>,
    pub photos: u64,
    pub rejects: u64,
    /// A photo has a flag, or cull suggestions were made, or the trip has no RAW for the cull to measure.
    pub culled: bool,
    pub edited: u64,
    pub exported: u64,
    /// Exported, then edited again.
    pub changed: u64,
    pub never_exported: u64,
    /// The folders its exported files are in now, the latest export's first.
    pub exports_dirs: Vec<PathBuf>,
    pub backup: TripBackup,
    /// Null for a folder added with "Add folder".
    pub card: Option<TripCard>,
    pub next: TripStep,
    pub also: Option<TripAlso>,
    /// The same two while backing up and clearing the card are hidden (setting `show_backup`).
    pub next_without_backup: TripStep,
    pub also_without_backup: Option<TripAlso>,
}

/// What `next_step` needs beside the counts.
#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    /// A photo's current edit was made by the person.
    by_hand: bool,
    /// A backup started after the newest export left the exports out: the person's choice.
    exports_left_out: bool,
}

/// The status table of S13 §3.8, first match wins.
fn next_step(s: &TripStatus, seen: Seen) -> (TripStep, Option<TripAlso>) {
    let b = &s.backup;
    let kept = s.photos - s.rejects;
    let freeable = s.card.is_some_and(|c| c.freeable > 0);
    let all_exported = s.exported == kept;
    // An added folder cannot back up edits, so they never hold its step back.
    let edits_saved = s.card.is_none() || b.edits.all();
    let done = (
        TripStep::Done,
        (b.exports.files > 0).then_some(TripAlso::OpenExports),
    );
    if kept == 0 {
        return match (b.videos.all(), freeable) {
            (false, _) => (TripStep::BackUp, None),
            (_, true) => (TripStep::FreeCard, None),
            _ => done,
        };
    }
    if all_exported
        && (!b.raws.all() || !edits_saved || (!b.exports.all() && !seen.exports_left_out))
    {
        return (TripStep::BackUp, None);
    }
    let started = seen.by_hand || s.exported + s.changed > 0;
    // A trip being worked on keeps Export first (S13 §3.8); Free card stays reachable from the step bar.
    if b.raws.all() && freeable && (all_exported || !started) {
        return (TripStep::FreeCard, None);
    }
    if all_exported {
        return done;
    }
    let back_up = !(b.raws.all() && edits_saved && b.exports.all());
    let back_up = back_up.then_some(TripAlso::BackUp);
    match (started, s.culled, s.card.is_some()) {
        (true, ..) => (TripStep::Export, back_up),
        (_, false, true) => (TripStep::Cull, Some(TripAlso::Edit)),
        _ => (TripStep::Edit, back_up),
    }
}

/// The step after backing up and clearing the card, for when those two are hidden.
fn without_backup(s: &TripStatus) -> (TripStep, Option<TripAlso>) {
    let done = (
        TripStep::Done,
        (!s.exports_dirs.is_empty()).then_some(TripAlso::OpenExports),
    );
    match s.next {
        // Free card also comes before the export, for a trip nobody worked on yet.
        TripStep::FreeCard if s.exported < s.photos - s.rejects => {
            if s.culled || s.card.is_none() {
                (TripStep::Edit, None)
            } else {
                (TripStep::Cull, Some(TripAlso::Edit))
            }
        }
        TripStep::BackUp | TripStep::FreeCard => done,
        next => (next, s.also.filter(|a| *a != TripAlso::BackUp)),
    }
}

/// What the library knows, read once for any number of trips.
struct Facts {
    photos: HashMap<Hash, PhotoNow>,
    exports: HashMap<Hash, Vec<ExportedFile>>,
    // ponytail: every run's file list is parsed; keep the two sets in a table if the log grows to thousands of runs
    runs: Vec<(BackupRun, Vec<RunFile>)>,
}

impl Facts {
    fn read(lib: &Library) -> Result<Self, TripError> {
        Ok(Self {
            photos: lib.photos_now()?,
            exports: lib.exported_files()?,
            runs: lib.runs_with_files()?,
        })
    }

    /// The counts that do not need a card. `photos` = (hash, file name, v1 reject).
    fn status(
        &self,
        lib: &Library,
        unit: &Unit,
        photos: &[(Hash, String, bool)],
    ) -> Result<(TripStatus, Seen), TripError> {
        let mut s = TripStatus {
            name: unit.name().into(),
            photos: photos.len() as u64,
            ..Default::default()
        };
        let mut seen = Seen::default();
        let runs: Vec<&(BackupRun, Vec<RunFile>)> =
            self.runs.iter().filter(|(r, _)| unit.owns(r)).collect();
        s.backup.last_run = runs.first().map(|(r, _)| TripLastRun {
            id: r.id,
            at: r.at.clone(),
            state: r.state,
        });
        let good = || runs.iter().filter(|(r, _)| r.state != RunState::Damaged);
        let mut newest_export = "";
        let mut dirs: BTreeMap<&Path, &str> = BTreeMap::new();
        for (hash, _, v1_reject) in photos {
            let now = self.photos.get(hash);
            s.culled |= now.is_some_and(|p| p.flag != Flag::None);
            for f in self.exports.get(hash).into_iter().flatten() {
                if !f.path.is_file() {
                    continue; // deleted by the person
                }
                newest_export = newest_export.max(&f.at);
                if let Some(d) = f.path.parent() {
                    let at = dirs.entry(d).or_default();
                    *at = (*at).max(&f.at);
                }
                s.backup.exports.files += 1;
                let saved = good().any(|(r, files)| {
                    files.iter().any(|b| {
                        b.part == Part::Exports
                            && b.src.as_ref() == Some(&f.path)
                            && match &f.hash {
                                Some(h) => *h == b.hash,
                                None => r.at >= f.at,
                            }
                    })
                });
                s.backup.exports.saved += u64::from(saved);
            }
            if now.map_or(*v1_reject, |p| p.flag == Flag::Reject) {
                s.rejects += 1;
                continue;
            }
            seen.by_hand |= now.is_some_and(|p| p.by_hand);
            s.edited += u64::from(now.is_some_and(|p| p.edited));
            match now.map_or(ExportState::Left, |p| p.export) {
                ExportState::Exported => s.exported += 1,
                ExportState::Changed => s.changed += 1,
                ExportState::Left => s.never_exported += 1,
            }
        }
        seen.exports_left_out = runs
            .iter()
            .any(|(r, _)| !r.parts.exports && r.at.as_str() >= newest_export);
        let mut dirs: Vec<_> = dirs.into_iter().collect();
        dirs.sort_by(|a, b| b.1.cmp(a.1));
        s.exports_dirs = dirs.into_iter().map(|(d, _)| d.into()).collect();
        if unit.has_card() {
            let saved: HashSet<&str> = good()
                .flat_map(|(_, files)| files)
                .filter(|f| f.part == Part::Edits)
                .map(|f| f.hash.as_str())
                .collect();
            let names: Vec<_> = photos
                .iter()
                .map(|(h, n, _)| (h.clone(), n.clone()))
                .collect();
            for (_, _, text) in lib.edit_backups(&names)? {
                s.backup.edits.files += 1;
                let h = blake3::hash(text.as_bytes()).to_hex();
                s.backup.edits.saved += u64::from(saved.contains(h.as_str()));
            }
        }
        Ok((s, seen))
    }

    fn of(&self, lib: &Library, unit: &Unit) -> Result<TripStatus, TripError> {
        let (mut s, seen) = match unit {
            Unit::Folder { id, .. } => {
                let photos: Vec<_> = lib
                    .folder_photos(*id)?
                    .into_iter()
                    .map(|(h, p)| (h, super::file_name(&p.to_string_lossy()), false))
                    .collect();
                let (mut s, seen) = self.status(lib, unit, &photos)?;
                s.folder = Some(*id);
                let pending = lib.folder_pending(*id)?;
                s.photos += pending;
                s.never_exported += pending;
                (s, seen)
            }
            Unit::Trip(name) => self.trip(lib, unit, name)?,
        };
        (s.next, s.also) = next_step(&s, seen);
        (s.next_without_backup, s.also_without_backup) = without_backup(&s);
        Ok(s)
    }

    fn trip(
        &self,
        lib: &Library,
        unit: &Unit,
        name: &str,
    ) -> Result<(TripStatus, Seen), TripError> {
        // opened as it is: `open_shoot` would hash every edit of the trip again
        let ix = Index::open(&shoot::index_path(name))?;
        let photos = ix.all()?;
        let list: Vec<_> = photos
            .iter()
            .map(|p| {
                (
                    p.blake3.clone(),
                    super::file_name(&p.cache_path),
                    p.cull == "reject",
                )
            })
            .collect();
        let (mut s, seen) = self.status(lib, unit, &list)?;
        s.trip = Some(name.into());
        s.folder = super::folder_exactly(lib, &dir_of(name))?;
        s.culled |= photos
            .iter()
            .any(|p| p.suggestion.is_some() || !p.cull.is_empty())
            || !photos.iter().any(crate::cull::measurable);
        let files = backup::card_files_by(&ix, |h, cull| {
            Ok(self
                .photos
                .get(h)
                .map_or(cull == "reject", |p| p.flag == Flag::Reject))
        })?;
        let mut at: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for b in ix.backups()? {
            if b.state == "verified" {
                at.entry(b.remote).or_default().insert(b.card_path);
            }
        }
        let saved = |f: &&CardFile| at.values().any(|v| v.contains(&f.card_path));
        let (videos, raws): (Vec<&CardFile>, Vec<&CardFile>) = files
            .iter()
            .filter(|f| !f.reject)
            .partition(|f| f.kind == Kind::Video);
        let count = |v: &[&CardFile]| SavedCount {
            files: v.len() as u64,
            saved: v.iter().filter(|f| saved(f)).count() as u64,
        };
        (s.backup.raws, s.backup.videos) = (count(&raws), count(&videos));
        s.backup.raw_dests = at
            .iter()
            .filter(|(_, v)| !raws.is_empty() && raws.iter().all(|f| v.contains(&f.card_path)))
            .map(|(k, _)| match k.strip_prefix("local:") {
                Some(d) => Dest::Local(d.into()),
                None => Dest::Remote(k.clone()),
            })
            .collect();
        let on_card = files
            .iter()
            .filter(|f| Path::new(&f.card_path).exists())
            .count() as u64;
        let root = ix.meta("card_root")?;
        let free = freecard::derive_from(&ix, name, &files, false)?;
        s.card = Some(TripCard {
            present: on_card > 0 || root.is_some_and(|r| Path::new(&r).is_dir()),
            on_card,
            freeable: free.files.len() as u64,
            freeable_bytes: free.bytes,
            freed: freecard::freed(&ix, &files)?,
        });
        Ok((s, seen))
    }
}

/// The status of a trip, of a library folder, or of the newest trip when neither is given.
pub fn status(
    lib: &Library,
    trip: Option<&str>,
    folder: Option<FolderId>,
) -> Result<TripStatus, TripError> {
    let shoots: Vec<String> = trip.map(String::from).into_iter().collect();
    let unit = units(lib, &shoots, folder)?
        .into_iter()
        .next()
        .ok_or_else(|| io("no trip"))?;
    Facts::read(lib)?.of(lib, &unit)
}

/// `list` with every trip's status.
pub fn list_status(lib: &Library) -> Result<Vec<Trip>, TripError> {
    let facts = Facts::read(lib)?;
    let mut trips = list(lib)?;
    for t in &mut trips {
        // one unreadable index must not hide the other trips
        match facts.of(lib, &Unit::Trip(t.name.clone())) {
            Ok(s) => t.status = Some(s),
            Err(e) => log::warn!("status of trip {}: {e}", t.name),
        }
    }
    Ok(trips)
}

// ---------- backup of RAWs, edits and exports ----------

/// What a status or a backup is about: a trip, or a library folder no card was imported into.
enum Unit {
    Trip(String),
    Folder {
        id: FolderId,
        path: PathBuf,
        name: String,
    },
}

impl Unit {
    fn name(&self) -> &str {
        match self {
            Self::Trip(name) | Self::Folder { name, .. } => name,
        }
    }
    fn has_card(&self) -> bool {
        matches!(self, Self::Trip(_))
    }
    fn owns(&self, r: &BackupRun) -> bool {
        match self {
            Self::Trip(name) => r.folder.is_none() && r.trip == *name,
            Self::Folder { path, .. } => r.folder.as_ref() == Some(path),
        }
    }
}

/// The trips `shoots` (empty = the newest), or the library folder `folder`, which is its trip when it has one.
fn units(
    lib: &Library,
    shoots: &[String],
    folder: Option<FolderId>,
) -> Result<Vec<Unit>, TripError> {
    let Some(id) = folder else {
        return Ok(resolve(shoots)?.into_iter().map(Unit::Trip).collect());
    };
    let arg = |why: &str| TripError::Arg { why: why.into() };
    if !shoots.is_empty() {
        return Err(arg("give trips or a folder, not both"));
    }
    if let Some(t) = list(lib)?.into_iter().find(|t| t.folder == Some(id)) {
        return Ok(vec![Unit::Trip(t.name)]);
    }
    let f = lib.folders()?.into_iter().find(|f| f.id == id);
    let path = f.ok_or_else(|| arg("unknown folder id"))?.path;
    let name = super::file_name(&path.to_string_lossy());
    Ok(vec![Unit::Folder { id, path, name }])
}

/// What to back up, and where. `exports_dest` None = beside the RAWs.
#[derive(Debug, Clone)]
pub struct BackupRequest {
    pub shoots: Vec<String>,
    pub folder: Option<FolderId>,
    pub dest: Dest,
    pub exports_dest: Option<Dest>,
    pub parts: BackupParts,
    pub opts: Opts,
}

impl BackupRequest {
    fn units(&self, lib: &Library) -> Result<Vec<Unit>, TripError> {
        let p = self.parts;
        let arg = |why: &str| TripError::Arg { why: why.into() };
        if !(p.raws || p.edits || p.exports) {
            return Err(arg("choose what to back up: RAW files, edits or exports"));
        }
        let units = units(lib, &self.shoots, self.folder)?;
        if (p.raws || p.edits) && !units.iter().all(Unit::has_card) {
            return Err(arg(
                "these photos did not come from a card; only their exports can be backed up",
            ));
        }
        Ok(units)
    }
    fn exports_to(&self) -> &Dest {
        self.exports_dest.as_ref().unwrap_or(&self.dest)
    }
}

/// The photos of a unit: hash and file name.
fn photos(lib: &Library, u: &Unit) -> Result<Vec<(Hash, String)>, TripError> {
    Ok(match u {
        Unit::Trip(name) => Index::open(&shoot::index_path(name))?
            .all()?
            .into_iter()
            .map(|p| (p.blake3, super::file_name(&p.cache_path)))
            .collect(),
        Unit::Folder { id, .. } => lib
            .folder_photos(*id)?
            .into_iter()
            .map(|(h, p)| (h, super::file_name(&p.to_string_lossy())))
            .collect(),
    })
}

/// The exported files of `photos` that are still there: (photo, path, size).
fn exports_of(
    exports: &HashMap<Hash, Vec<ExportedFile>>,
    photos: &[(Hash, String)],
) -> Vec<(Hash, PathBuf, u64)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (h, _) in photos {
        for f in exports.get(h).into_iter().flatten() {
            let size = f.path.metadata().ok().filter(|m| m.is_file());
            if let (Some(m), true) = (size, seen.insert(f.path.clone())) {
                out.push((h.clone(), f.path.clone(), m.len()));
            }
        }
    }
    out
}

/// What `backup_trips` would do now. Reads only the index and the library, and copies nothing.
pub fn backup_trips_plan(lib: &Library, req: &BackupRequest) -> Result<BackupPlan, TripError> {
    let units = req.units(lib)?;
    let names: Vec<String> = units.iter().map(|u| u.name().to_string()).collect();
    let under = |d: &Dest| {
        let all: Vec<String> = names.iter().map(|n| backup::join(&d.root(), n)).collect();
        all.join(", ")
    };
    let mut out = match req.parts.raws {
        true => backup_plan_all(&names, &req.dest, &req.opts)?,
        false => BackupPlan {
            dest: under(&req.dest),
            ..Default::default()
        },
    };
    let exports = lib.exported_files()?;
    for u in &units {
        let photos = photos(lib, u)?;
        if req.parts.edits {
            out.edits += lib.edit_backups(&photos)?.len() as u64;
        }
        if req.parts.exports {
            for (_, _, size) in exports_of(&exports, &photos) {
                out.exports += 1;
                out.exports_bytes += size;
            }
        }
    }
    out.exports_dest = req.parts.exports.then(|| under(req.exports_to()));
    Ok(out)
}

/// The edits of `photos` as files in `stage`, ready for `put_files`. The name carries the content, so an edit
/// changed since the last backup goes beside the older one.
fn edit_files(
    lib: &Library,
    trip: &str,
    photos: &[(Hash, String)],
    stage: &Path,
) -> Result<Vec<RunFile>, TripError> {
    let mut out = Vec::new();
    for (photo, name, text) in lib.edit_backups(photos)? {
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        let stem = Path::new(&name).file_stem().unwrap_or_default();
        let tag = hash.get(..12).unwrap_or(&hash);
        let file = format!("{}-{tag}.json", stem.to_string_lossy());
        let src = stage.join(&file);
        std::fs::write(&src, &text)?;
        out.push(RunFile {
            part: Part::Edits,
            rel: format!("{trip}/edits/{file}"),
            hash,
            size: text.len() as u64,
            photo: Some(photo),
            src: Some(src),
            bad: None,
        });
    }
    Ok(out)
}

/// The RAW, JPEG and video copies a backup has at `dest`.
#[derive(Default)]
struct RawCopies {
    files: Vec<RunFile>,
    /// How many the options select.
    wanted: u64,
    /// When the copy verified longest ago was: a remote's verified files are not read again.
    oldest: Option<String>,
}

/// The verified copies of a trip at `dest`, without the card files that `failed` in this run.
fn raw_files(
    name: &str,
    dest: &Dest,
    o: &Opts,
    failed: &HashSet<String>,
) -> Result<RawCopies, TripError> {
    let ix = Index::open(&shoot::index_path(name))?;
    let files = backup::card_files(&ix)?;
    let (key, root) = (dest_key(dest), backup::join(&dest.root(), ""));
    let at: HashMap<String, (String, Option<String>)> = ix
        .backups()?
        .into_iter()
        .filter(|b| b.remote == key && b.state == "verified" && !failed.contains(&b.card_path))
        .map(|b| (b.card_path, (b.remote_path, b.verified_at)))
        .collect();
    let raw: HashMap<&str, &String> = files
        .iter()
        .filter(|f| f.kind == Kind::Arw)
        .filter_map(|f| Some((f.photo.as_deref()?, f.blake3.as_ref()?)))
        .collect();
    let selected = backup::selection(&files, o);
    let mut out = RawCopies {
        wanted: selected.len() as u64,
        ..Default::default()
    };
    out.files = selected
        .into_iter()
        .filter_map(|(_, f)| {
            let (path, when) = at.get(&f.card_path)?;
            let file = RunFile {
                part: match f.kind {
                    Kind::Video => Part::Videos,
                    _ => Part::Raws,
                },
                rel: path.strip_prefix(&root)?.to_string(),
                hash: f.blake3.clone()?,
                size: f.size,
                photo: f
                    .photo
                    .as_deref()
                    .and_then(|id| raw.get(id))
                    .map(|h| h.to_string()),
                src: Some(f.local.clone()),
                bad: None,
            };
            // SQLite's `datetime` as the library writes times
            let when = when.as_ref().map(|t| format!("{}Z", t.replace(' ', "T")));
            out.oldest = match (out.oldest.take(), when) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            Some(file)
        })
        .collect();
    Ok(out)
}

/// Backs up the chosen parts: the RAWs as `backup_all` does, then edits to `<dest>/<trip>/edits/` and exports to
/// `<exports dest>/<trip>/exports/`, each file checked by hash. Writes one run per trip to the log, also after a
/// cancel; a run again does only the rest. Only copies.
pub fn backup_trips(
    lib: &Library,
    req: &BackupRequest,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Report, TripError> {
    // the start: an export made while this runs is not in it
    let at = now();
    let units = req.units(lib)?;
    let names: Vec<String> = units.iter().map(|u| u.name().to_string()).collect();
    let exports = lib.exported_files()?;
    let stage = Staging::new()?;
    let mut work = Vec::new();
    for (i, u) in units.iter().enumerate() {
        let photos = photos(lib, u)?;
        let mut edits = Vec::new();
        if req.parts.edits {
            let dir = stage.0.join(i.to_string());
            std::fs::create_dir_all(&dir)?;
            edits = edit_files(lib, u.name(), &photos, &dir)?;
        }
        let files = match req.parts.exports {
            true => exports_of(&exports, &photos),
            false => Vec::new(),
        };
        work.push((u, edits, files));
    }
    let plan = match req.parts.raws {
        true => backup_plan_all(&names, &req.dest, &req.opts)?,
        false => BackupPlan::default(),
    };
    let raws = match req.dest {
        Dest::Remote(_) => plan.selected - plan.already_verified,
        Dest::Local(_) => plan.selected,
    };
    let more: usize = work.iter().map(|(_, a, b)| a.len() + b.len()).sum();
    let total = raws + more as u64;
    let mut rep = match req.parts.raws {
        true => backup_all(
            &names,
            &req.dest,
            &req.opts,
            &|p| progress(Progress { total, ..p }),
            cancel,
        )?,
        false => Report {
            dest: backup_trips_plan(lib, req)?.dest,
            ..Default::default()
        },
    };
    let raws_failed: HashSet<String> = rep
        .failed
        .iter()
        .filter_map(|f| Some(f.get("file")?.as_str()?.to_string()))
        .collect();
    let mut done = raws;
    let mut tick = |f: &RunFile| {
        done += 1;
        progress(Progress {
            done,
            total,
            current: f.src.clone(),
        });
    };
    // A destination that fails as a whole fails its files, so what did get there is still logged.
    let mut put = |dest: &Dest, items: Vec<RunFile>| -> Added {
        put_files(dest, items.clone(), &mut tick, cancel).unwrap_or_else(|e| Added {
            failed: items
                .iter()
                .map(|f| serde_json::json!({ "file": f.rel, "error": e.to_string() }))
                .collect(),
            ..Default::default()
        })
    };
    for (u, edits, exports) in work {
        let RawCopies {
            mut files,
            mut wanted,
            oldest,
        } = match req.parts.raws {
            true => raw_files(u.name(), &req.dest, &req.opts, &raws_failed)?,
            false => RawCopies::default(),
        };
        wanted += (edits.len() + exports.len()) as u64;
        let mut unread = Vec::new();
        let exports = exports
            .into_iter()
            .filter_map(|(photo, src, size)| match shoot::hash_file(&src) {
                Ok(hash) => Some(RunFile {
                    part: Part::Exports,
                    rel: format!(
                        "{}/exports/{}",
                        u.name(),
                        super::file_name(&src.to_string_lossy())
                    ),
                    hash,
                    size,
                    photo: Some(photo),
                    src: Some(src),
                    bad: None,
                }),
                Err(e) => {
                    unread.push(serde_json::json!({ "file": src, "error": e.to_string() }));
                    None
                }
            })
            .collect();
        rep.failed.append(&mut unread);
        for (dest, items) in [(&req.dest, edits), (req.exports_to(), exports)] {
            let mut a = put(dest, items);
            rep.failed.append(&mut a.failed);
            rep.bytes += a.bytes;
            rep.cancelled |= a.cancelled;
            for f in &mut a.files {
                match f.part {
                    Part::Exports => rep.exports += 1,
                    _ => {
                        rep.edits += 1;
                        f.src = None; // a staged file, gone after this
                    }
                }
            }
            files.append(&mut a.files);
        }
        if files.is_empty() {
            continue; // nothing of this trip is in the backup
        }
        let n = |p: Part| files.iter().filter(|f| f.part == p).count() as u64;
        let failed = wanted.saturating_sub(files.len() as u64);
        let verified_at = oldest.into_iter().fold(now(), std::cmp::min);
        let run = BackupRun {
            id: 0,
            at: at.clone(),
            trip: u.name().into(),
            folder: match u {
                Unit::Trip(_) => None,
                Unit::Folder { path, .. } => Some(path.clone()),
            },
            dest: (n(Part::Exports) < files.len() as u64).then(|| req.dest.clone()),
            exports_dest: (n(Part::Exports) > 0).then(|| req.exports_to().clone()),
            parts: req.parts,
            raws: n(Part::Raws),
            videos: n(Part::Videos),
            edits: n(Part::Edits),
            exports: n(Part::Exports),
            bytes: files.iter().map(|f| f.size).sum(),
            failed,
            damaged: 0,
            verified_at: Some(verified_at),
            state: match failed {
                0 => RunState::Verified,
                _ => RunState::Incomplete,
            },
            connected: None,
        };
        rep.runs.push(lib.insert_run(&run, files)?);
    }
    Ok(rep)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Ten kept photos of a card trip: nothing done, the card holds everything, nothing backed up.
    fn trip() -> TripStatus {
        TripStatus {
            photos: 12,
            rejects: 2,
            never_exported: 10,
            backup: TripBackup {
                raws: SavedCount {
                    files: 10,
                    saved: 0,
                },
                ..Default::default()
            },
            card: Some(TripCard {
                present: true,
                on_card: 12,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn export(s: &mut TripStatus, n: u64) {
        (s.exported, s.never_exported) = (n, 10 - n);
        s.backup.exports.files = n;
    }

    fn save(s: &mut TripStatus) {
        s.backup.raws.saved = s.backup.raws.files;
        s.backup.exports.saved = s.backup.exports.files;
        if let Some(c) = &mut s.card {
            c.freeable = 10;
        }
    }

    #[test]
    fn s15_hidden_backup_is_never_the_next_step() {
        use TripStep::*;
        let at = |s: &mut TripStatus, next, also| {
            (s.next, s.also) = (next, also);
            without_backup(s)
        };
        let mut s = trip();
        // nobody worked on it yet: the photos come first
        assert_eq!(at(&mut s, FreeCard, None), (Cull, Some(TripAlso::Edit)));
        s.culled = true;
        assert_eq!(at(&mut s, FreeCard, None), (Edit, None));
        // every other step is the same, without the backup beside it
        let also = Some(TripAlso::BackUp);
        assert_eq!(at(&mut s, Export, also), (Export, None));
        export(&mut s, 10);
        for next in [BackUp, FreeCard] {
            assert_eq!(at(&mut s, next, None), (Done, None));
        }
        s.exports_dirs = vec!["out".into()];
        assert_eq!(
            at(&mut s, BackUp, None),
            (Done, Some(TripAlso::OpenExports))
        );
    }

    /// Every row of the S13 §3.8 table.
    #[test]
    fn s13_a8_next_step_follows_the_table() {
        use TripStep::*;
        let new = Seen::default();
        let hand = Seen {
            by_hand: true,
            ..new
        };
        let open = Some(TripAlso::OpenExports);
        let also_back_up = Some(TripAlso::BackUp);

        // imported, nothing culled or edited
        let mut s = trip();
        assert_eq!(next_step(&s, new), (Cull, Some(TripAlso::Edit)));
        // culled, nothing edited by the person
        s.culled = true;
        assert_eq!(next_step(&s, new), (Edit, also_back_up));
        // being edited, some photos not exported
        s.edited = 4;
        assert_eq!(next_step(&s, hand), (Export, also_back_up));
        // some exported, some not
        export(&mut s, 4);
        assert_eq!(next_step(&s, new), (Export, also_back_up));
        // all exported, one edited again since
        export(&mut s, 10);
        (s.exported, s.changed) = (9, 1);
        assert_eq!(next_step(&s, hand), (Export, also_back_up));
        // all kept photos exported
        export(&mut s, 10);
        assert_eq!(next_step(&s, hand), (BackUp, None));
        // the RAWs are saved, the new exports are not
        save(&mut s);
        s.backup.exports.saved = 0;
        assert_eq!(next_step(&s, hand), (BackUp, None));
        // a later backup left the exports out: the person's choice
        let chosen = Seen {
            exports_left_out: true,
            ..hand
        };
        assert_eq!(next_step(&s, chosen), (FreeCard, None));
        // backed up and verified, the card still holds the files
        save(&mut s);
        assert_eq!(next_step(&s, hand), (FreeCard, None));
        // saved, card still full, but one photo edited again: Export stays first
        (s.exported, s.changed) = (9, 1);
        assert_eq!(next_step(&s, hand), (Export, None));
        export(&mut s, 10);
        save(&mut s);
        // card freed
        s.card = Some(TripCard {
            freed: true,
            ..Default::default()
        });
        assert_eq!(next_step(&s, hand), (Done, open));
        // everything saved, card not connected
        s.card = Some(TripCard::default());
        assert_eq!(next_step(&s, hand), (Done, open));

        // backed up right after import: free the card, then go on
        let mut s = trip();
        save(&mut s);
        assert_eq!(next_step(&s, new), (FreeCard, None));
        s.card = Some(TripCard::default());
        assert_eq!(next_step(&s, new), (Cull, Some(TripAlso::Edit)));
        s.culled = true;
        assert_eq!(next_step(&s, new), (Edit, None));

        // only rejects: nothing to do but free what is saved; videos alone still want a backup
        let mut s = trip();
        (s.photos, s.never_exported, s.backup.raws.files) = (2, 0, 0);
        assert_eq!(next_step(&s, new), (Done, None));
        s.backup.videos.files = 1;
        assert_eq!(next_step(&s, new), (BackUp, None));

        // "Add folder": edit, export, exports backup; never cull, RAW backup or free card
        let mut s = trip();
        (s.card, s.backup.raws.files) = (None, 0);
        assert_eq!(next_step(&s, new), (Edit, None));
        assert_eq!(next_step(&s, hand), (Export, None));
        export(&mut s, 4);
        assert_eq!(next_step(&s, hand), (Export, also_back_up));
        export(&mut s, 10);
        assert_eq!(next_step(&s, hand), (BackUp, None));
        save(&mut s);
        assert_eq!(next_step(&s, hand), (Done, open));
    }
}
