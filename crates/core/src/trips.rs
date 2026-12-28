// SPDX-License-Identifier: GPL-3.0-or-later
//! Trips (S13): a card split into trips before import, and trips renamed or merged later.
//!
//! A trip is a v1 shoot: one `<trip>.sqlite` index in `data_dir()` and one folder `<root>/<trip>/`
//! (recorded as the index's `meta dir`; shoots imported before trips live in `cache_dir()/<trip>`).
//! The trip rule (§3.1) is [`group`], a pure function over `(file, day)` pairs.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::backup::{self, BackupPlan, Dest, Opts, Report};
use crate::cull::SuggestReport;
use crate::edit::EditError;
use crate::failpoint;
use crate::freecard::{self, Outcome, Plan, Skip};
use crate::index::{self, Index};
use crate::library::{FileState, FileStep, FolderId, Library, OnFile, Progress};
use crate::shoot::{self, CardItem, ImportReport};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

mod flow;
pub use flow::*;

// ---------- errors ----------

/// Why a trip operation failed (S13 §4). `code()` is the stable code.
#[derive(Debug)]
pub enum TripError {
    /// `E_TRIP_EXISTS`: the name is taken by an index or a folder.
    Exists { name: String },
    /// `E_TRIP_COLLISION`: a merge would put two files or photos with one name in one trip.
    Collision { names: Vec<String> },
    /// `E_TRIP_UNKNOWN`: no trip (index) with this name.
    Unknown { name: String },
    /// `E_IPC_ARG`: a bad name, date or selection.
    Arg { why: String },
    /// The library's own error, with its own code.
    Library(EditError),
    /// A v1 card function or the file system failed (`E_V1`, v1's own text).
    Io { cause: String },
}

impl TripError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Exists { .. } => "E_TRIP_EXISTS",
            Self::Collision { .. } => "E_TRIP_COLLISION",
            Self::Unknown { .. } => "E_TRIP_UNKNOWN",
            Self::Arg { .. } => "E_IPC_ARG",
            Self::Library(e) => e.code(),
            Self::Io { .. } => "E_V1",
        }
    }

    pub fn detail(&self) -> Value {
        match self {
            Self::Exists { name } | Self::Unknown { name } => json!({ "name": name }),
            Self::Collision { names } => json!({ "names": names }),
            Self::Arg { why } => json!({ "why": why }),
            Self::Library(e) => e.detail(),
            Self::Io { cause } => json!({ "cause": cause }),
        }
    }
}

impl std::fmt::Display for TripError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exists { name } => {
                write!(
                    f,
                    "A trip or folder named \"{name}\" already exists. Choose another name."
                )
            }
            Self::Collision { names } => write!(
                f,
                "Both trips hold files with the same name ({}). Nothing was moved.",
                names.join(", ")
            ),
            Self::Unknown { name } => write!(f, "There is no trip named \"{name}\"."),
            Self::Arg { why } => f.write_str(why),
            Self::Library(e) => e.fmt(f),
            Self::Io { cause } => f.write_str(cause),
        }
    }
}

impl std::error::Error for TripError {}

impl From<EditError> for TripError {
    fn from(e: EditError) -> Self {
        Self::Library(e)
    }
}

impl From<shoot::Error> for TripError {
    fn from(e: shoot::Error) -> Self {
        Self::Io {
            cause: e.to_string(),
        }
    }
}

impl From<std::io::Error> for TripError {
    fn from(e: std::io::Error) -> Self {
        Self::Io {
            cause: e.to_string(),
        }
    }
}

impl From<rusqlite::Error> for TripError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Io {
            cause: e.to_string(),
        }
    }
}

impl From<crate::cull::Error> for TripError {
    fn from(e: crate::cull::Error) -> Self {
        Self::Io {
            cause: e.to_string(),
        }
    }
}

fn io(cause: impl std::fmt::Display) -> TripError {
    TripError::Io {
        cause: cause.to_string(),
    }
}

// ---------- the trip rule (pure) ----------

/// Days since 1970-01-01 of `YYYY-MM-DD` (the first 10 chars of `s`); None unless a real date.
pub fn day_number(s: &str) -> Option<i64> {
    let s = s.get(..10)?;
    let b = s.as_bytes();
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let y: i64 = s.get(..4)?.parse().ok()?;
    let m: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    from_ymd(y, m, d)
}

fn from_ymd(y: i64, m: i64, d: i64) -> Option<i64> {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let len = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=len).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil, the inverse of `shoot::civil_date`.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// `YYYY-MM-DD` of a day number.
pub fn ymd(day: i64) -> String {
    shoot::civil_date(day)
}

/// §3.1 item 4: `YYYY-MM-DD` for one day, `YYYY-MM-DD to MM-DD` for several.
pub fn proposed_name(start: i64, end: i64) -> String {
    let s = ymd(start);
    if end == start {
        return s;
    }
    let e = ymd(end);
    format!("{s} to {}", e.get(5..).unwrap_or(&e))
}

/// §3.1 item 3: the end day a trip's name gives, when the name is exactly `YYYY-MM-DD` or
/// `YYYY-MM-DD to MM-DD` (an end month earlier than the start month is in the next year).
pub fn name_end_day(name: &str) -> Option<i64> {
    if name.len() == 10 {
        return day_number(name);
    }
    let (start, end) = name.split_once(" to ")?;
    if start.len() != 10 || end.len() != 5 || end.as_bytes().get(2) != Some(&b'-') {
        return None;
    }
    day_number(start)?;
    let y: i64 = start.get(..4)?.parse().ok()?;
    let sm: i64 = start.get(5..7)?.parse().ok()?;
    let m: i64 = end.get(..2)?.parse().ok()?;
    let d: i64 = end.get(3..)?.parse().ok()?;
    from_ymd(if m < sm { y + 1 } else { y }, m, d)
}

/// One group the rule makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Group<T> {
    pub start: i64,
    pub end: i64,
    pub files: Vec<T>,
    /// The existing trip this group joins (§3.1 item 3).
    pub joins: Option<String>,
    /// The joined trip's name, else `proposed_name(start, end)`.
    pub name: String,
}

/// Gap in days from a group's last day that starts a new group (§3.1 item 2).
pub const SPLIT_GAP: i64 = 3;
/// A group starting this many days (or fewer) after an existing trip's last day joins it.
pub const JOIN_WITHIN: i64 = 2;

/// The trip rule (§3.1 items 2–4) over `(file, day)` pairs and `(existing trip, last day)`.
pub fn group<T: Clone>(files: &[(T, i64)], existing: &[(String, i64)]) -> Vec<Group<T>> {
    let mut sorted: Vec<&(T, i64)> = files.iter().collect();
    sorted.sort_by_key(|(_, d)| *d);
    let mut out: Vec<Group<T>> = Vec::new();
    for (f, d) in sorted {
        match out.last_mut() {
            Some(g) if *d - g.end < SPLIT_GAP => {
                g.end = *d;
                g.files.push(f.clone());
            }
            _ => out.push(Group {
                start: *d,
                end: *d,
                files: vec![f.clone()],
                joins: None,
                name: String::new(),
            }),
        }
    }
    for g in &mut out {
        g.joins = existing
            .iter()
            .filter(|(_, last)| (0..=JOIN_WITHIN).contains(&(g.start - *last)))
            .max_by_key(|(_, last)| *last)
            .map(|(n, _)| n.clone());
        g.name = g
            .joins
            .clone()
            .unwrap_or_else(|| proposed_name(g.start, g.end));
    }
    out
}

// ---------- shoots on disk ----------

/// Where new trips go by default: `~/Pictures/rawflow`; `RAWFLOW_PHOTO_DIR` overrides it (tests).
pub fn default_root() -> PathBuf {
    std::env::var_os("RAWFLOW_PHOTO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| shoot::home().join("Pictures/rawflow"))
}

/// A name that may be an existing shoot: one path component, not empty, no leading dot, no
/// separator (like `check_shoot`).
fn check_component(name: &str) -> Result<(), TripError> {
    if name.trim().is_empty() || name.starts_with('.') || name.contains(['/', '\\', '\0']) {
        return Err(TripError::Arg {
            why: format!("bad trip name {name:?}"),
        });
    }
    Ok(())
}

/// A name for a new trip: one path component (`check_component`), no space at either end, and
/// not `Exports` in any case (the export folder beside the trips, S13 §2 item 3).
pub fn check_name(name: &str) -> Result<(), TripError> {
    check_component(name)?;
    if name.trim() != name {
        return Err(TripError::Arg {
            why: format!("trip name {name:?} starts or ends with a space"),
        });
    }
    if name.eq_ignore_ascii_case("exports") {
        return Err(TripError::Arg {
            why: format!("{name:?} is the export folder; choose another trip name"),
        });
    }
    Ok(())
}

/// Every shoot with an index in `data_dir()`, sorted.
fn shoot_names() -> Result<Vec<String>, TripError> {
    let rd = match std::fs::read_dir(shoot::data_dir()) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for e in rd {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == "sqlite") {
            if let Some(s) = p.file_stem() {
                out.push(s.to_string_lossy().into_owned());
            }
        }
    }
    out.sort();
    Ok(out)
}

fn exists(name: &str) -> bool {
    shoot::index_path(name).exists()
}

fn peek(name: &str) -> Result<index::Peek, TripError> {
    Ok(index::peek(&shoot::index_path(name))?)
}

/// A trip's folder: its index's `meta dir`, else `cache_dir()/<shoot>` (shoots from before trips).
pub fn dir_of(shoot_name: &str) -> PathBuf {
    peek(shoot_name)
        .ok()
        .and_then(|p| p.meta.get("dir").map(PathBuf::from))
        .unwrap_or_else(|| shoot::cache_dir().join(shoot_name))
}

/// The last capture day of a trip: `meta last_day`, else the end its name gives.
fn last_day(name: &str, p: &index::Peek) -> Option<i64> {
    p.meta
        .get("last_day")
        .and_then(|d| day_number(d))
        .or_else(|| name_end_day(name))
}

fn file_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A photo or video imported into a shoot: its card path and BLAKE3 (`None` for a video no
/// backup hashed yet).
struct Known {
    src: String,
    hash: Option<String>,
    local: Option<PathBuf>,
}

/// Every photo and video imported into any shoot except `but`, by `(file name, size)`.
fn imported_except(but: Option<&str>) -> Result<HashMap<(String, u64), Vec<Known>>, TripError> {
    let mut out: HashMap<(String, u64), Vec<Known>> = HashMap::new();
    for s in shoot_names()? {
        if Some(s.as_str()) == but {
            continue;
        }
        let p = peek(&s)?;
        for (((src, size), hash), local) in p.files.into_iter().zip(p.hashes).zip(p.locals) {
            out.entry((file_name(&src), size))
                .or_default()
                .push(Known { src, hash, local });
        }
    }
    Ok(out)
}

/// §3.1 item 5: the card file `m` is a photo or video already imported into one of `known`
/// (same name and size): its BLAKE3 equals a recorded one. A video with no recorded hash is
/// compared with its recorded card path when that file is still there; when nothing can be
/// compared the file counts as new (imported again rather than lost). So does one whose copy is gone from that trip.
fn same_as_known(m: &Media, known: Option<&Vec<Known>>) -> Result<bool, TripError> {
    let there = |k: &&Known| k.local.as_ref().is_none_or(|p| p.exists());
    let known: Vec<&Known> = known.into_iter().flatten().filter(there).collect();
    if known.is_empty() {
        return Ok(false);
    }
    let mine = shoot::hash_file(&m.path)?;
    for k in known {
        let theirs = match &k.hash {
            Some(h) => Some(h.clone()),
            None => shoot::hash_file(Path::new(&k.src)).ok(),
        };
        if theirs.as_deref() == Some(mine.as_str()) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn with_sep(dir: &Path) -> String {
    let s = dir.display().to_string();
    if s.ends_with(std::path::MAIN_SEPARATOR) {
        s
    } else {
        format!("{s}{}", std::path::MAIN_SEPARATOR)
    }
}

/// The library folder that is exactly `dir`, if one was added.
fn folder_exactly(lib: &Library, dir: &Path) -> Result<Option<FolderId>, TripError> {
    let Ok(canon) = std::fs::canonicalize(dir) else {
        return Ok(None);
    };
    Ok(lib
        .folders()?
        .into_iter()
        .find(|f| f.path == canon)
        .map(|f| f.id))
}

/// Add `dir` to the library (or take the added folder that holds it) and scan it.
pub(crate) fn add_and_scan(lib: &Library, dir: &Path) -> Result<FolderId, TripError> {
    let id = match lib.add_folder(dir) {
        Ok(id) => id,
        Err(EditError::FolderNested { parent, .. }) => {
            let parent = PathBuf::from(parent);
            lib.folders()?
                .into_iter()
                .find(|f| f.path == parent)
                .map(|f| f.id)
                .ok_or_else(|| io(format!("library folder {} vanished", parent.display())))?
        }
        Err(e) => return Err(e.into()),
    };
    let paired = lib
        .settings()?
        .get("show_paired_jpegs")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    lib.scan(id, paired, &|_| {}, &AtomicBool::new(false))?;
    Ok(id)
}

// ---------- plan and import (§3.2) ----------

/// One trip the card holds (§3.2 item 1). Dates are `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlannedTrip {
    pub name: String,
    pub start: String,
    pub end: String,
    pub photos: u64,
    pub videos: u64,
    /// Photos (with their camera JPGs) and videos.
    pub bytes: u64,
    /// Of `photos` and `videos`, the files already imported into a shoot (never copied again;
    /// an estimate by file name and size, which `import` confirms by BLAKE3).
    pub already: u64,
    /// The existing trip this one joins.
    pub joins: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripPlan {
    pub src: PathBuf,
    /// Where new trips go unless the user picks another root.
    pub default_root: PathBuf,
    pub trips: Vec<PlannedTrip>,
    /// Files already imported (same estimate as `PlannedTrip::already`) whose day falls in no
    /// trip above: they make no trip of their own.
    pub already: u64,
    /// Files on the card rawflow cannot import, by lower-case extension; they are never offered for deletion.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub left_out: BTreeMap<String, u64>,
}

/// One trip to import: the files whose capture day is in `start..=end` go to `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripSel {
    pub name: String,
    pub start: String,
    pub end: String,
}

/// A planned trip as a person edits it: `include` is its checkbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TripRow {
    pub name: String,
    pub start: String,
    pub end: String,
    pub photos: u64,
    pub videos: u64,
    pub bytes: u64,
    pub already: u64,
    pub joins: Option<String>,
    pub include: bool,
}

/// What importing a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RowTag {
    AlreadyImported,
    AddsToExisting,
    NewTrip,
}

/// Why the selection cannot be imported. `alert`: an error to fix, not just nothing chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Problem {
    pub text: String,
    pub alert: bool,
}

/// `existing`: the names of the library's trips.
pub fn row_tag(row: &TripRow, existing: &[String]) -> RowTag {
    let files = row.photos.saturating_add(row.videos);
    if files > 0 && row.already >= files {
        return RowTag::AlreadyImported;
    }
    let name = row.name.trim();
    if row.joins.as_deref() == Some(name) || existing.iter().any(|e| e == name) {
        RowTag::AddsToExisting
    } else {
        RowTag::NewTrip
    }
}

/// Row `i` and the next become one: this row's start and name, the next row's end, the counts summed.
pub fn merge_next(rows: &mut Vec<TripRow>, i: usize) {
    if i + 1 >= rows.len() {
        return;
    }
    let b = rows.remove(i + 1);
    if let Some(a) = rows.get_mut(i) {
        a.end = b.end;
        a.photos = a.photos.saturating_add(b.photos);
        a.videos = a.videos.saturating_add(b.videos);
        a.bytes = a.bytes.saturating_add(b.bytes);
        a.already = a.already.saturating_add(b.already);
        a.include = a.include || b.include;
    }
}

pub fn selection_problem(rows: &[TripRow]) -> Option<Problem> {
    let names: Vec<&str> = rows
        .iter()
        .filter(|r| r.include)
        .map(|r| r.name.trim())
        .collect();
    let problem = |text: String, alert| Some(Problem { text, alert });
    if names.is_empty() {
        return problem("Tick at least one trip to import.".into(), false);
    }
    if names.contains(&"") {
        return problem("Every trip to import needs a name.".into(), true);
    }
    let twice = names
        .iter()
        .enumerate()
        .find(|(i, n)| names.iter().position(|m| m == *n) != Some(*i))?;
    problem(
        format!(
            "Two trips to import are named \"{}\". Give one another name, or merge them.",
            twice.1
        ),
        true,
    )
}

/// The ticked rows as the trips to import, names trimmed.
pub fn selection(rows: &[TripRow]) -> Vec<TripSel> {
    rows.iter()
        .filter(|r| r.include)
        .map(|r| TripSel {
            name: r.name.trim().to_string(),
            start: r.start.clone(),
            end: r.end.clone(),
        })
        .collect()
}

/// A photo or video on the card, with its capture day.
#[derive(Debug, Clone)]
struct Media {
    path: PathBuf,
    day: i64,
    video: bool,
    /// The file and its camera JPG.
    bytes: u64,
    size: u64,
    jpg: Option<PathBuf>,
}

fn mtime_day(p: &Path) -> Option<i64> {
    let t = p.metadata().ok()?.modified().ok()?;
    let secs = match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    };
    Some(secs.div_euclid(86_400))
}

/// §3.1 item 1: EXIF capture day (camera-local), else the mtime day (UTC).
// ponytail: mtime is UTC, EXIF is local; a video shot after local midnight may land a day
// early. Upgrade: read the video's own creation time.
fn capture_day(p: &Path, video: bool) -> Option<i64> {
    let exif = if video {
        None
    } else {
        crate::exif::captured_at(p).and_then(|c| day_number(&c))
    };
    exif.or_else(|| mtime_day(p))
}

/// The photos and videos under `src` with their days, and the files left out by extension. Read-only.
fn media(src: &Path) -> Result<(Vec<Media>, BTreeMap<String, u64>), TripError> {
    if !src.is_dir() {
        return Err(TripError::Arg {
            why: format!("{} is not a folder (is the card mounted?)", src.display()),
        });
    }
    let (items, other) = shoot::list_card(src)?;
    let mut out = Vec::new();
    for CardItem { path, video, jpg } in items {
        let size = path.metadata()?.len();
        let jpg_size = jpg.as_ref().and_then(|j| j.metadata().ok());
        let Some(day) = capture_day(&path, video) else {
            continue; // no EXIF and no mtime: not a file we can place
        };
        out.push(Media {
            path,
            day,
            video,
            bytes: size + jpg_size.map_or(0, |m| m.len()),
            size,
            jpg,
        });
    }
    Ok((out, shoot::by_extension(other.iter())))
}

/// A photo on a card, as the Import page shows it before and while it is copied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CardPhoto {
    /// The file on the card; `FileStep::path` names it so while it is copied.
    pub path: PathBuf,
    pub name: String,
    /// The capture day, `YYYY-MM-DD`, that puts it in a trip.
    pub day: String,
    /// The photo and its camera JPEG.
    pub bytes: u64,
    /// Imported before: the same estimate by name and size as `PlannedTrip::already`.
    pub already: bool,
}

/// The photos on the card at `src` by day, then path; videos are not copied and not listed. Read-only.
pub fn card_photos(src: &Path) -> Result<Vec<CardPhoto>, TripError> {
    let (files, _) = media(src)?;
    let seen = imported_except(None)?;
    let mut out: Vec<CardPhoto> = files
        .into_iter()
        .filter(|m| !m.video)
        .map(|m| {
            let key = (file_name(&m.path.display().to_string()), m.size);
            CardPhoto {
                already: seen.contains_key(&key),
                name: key.0,
                day: ymd(m.day),
                bytes: m.bytes,
                path: m.path,
            }
        })
        .collect();
    out.sort_by(|a, b| (&a.day, &a.path).cmp(&(&b.day, &b.path)));
    Ok(out)
}

/// Existing trips with a known last day.
fn existing_trips() -> Result<Vec<(String, i64)>, TripError> {
    let mut out = Vec::new();
    for s in shoot_names()? {
        if let Some(d) = last_day(&s, &peek(&s)?) {
            out.push((s, d));
        }
    }
    Ok(out)
}

/// §3.2 item 1: split the card at `src` into trips. Read-only: nothing is written or created.
/// Only the files not imported yet make the trips (§3.1 items 2–3), so a card that is part
/// imported still joins the trip it continues. A file counts as already imported when a shoot
/// holds one with the same name and size: a quick estimate (nothing is hashed here); `import`
/// confirms each by BLAKE3 before skipping it. Already-imported files are counted in the trip
/// whose days hold them (in `photos`/`videos`/`bytes` and `already`), else in the top-level
/// `already`.
pub fn plan(src: &Path) -> Result<TripPlan, TripError> {
    let (files, left_out) = media(src)?;
    let seen = imported_except(None)?;
    let is_seen =
        |m: &Media| seen.contains_key(&(file_name(&m.path.display().to_string()), m.size));
    let pairs: Vec<(usize, i64)> = files
        .iter()
        .enumerate()
        .filter(|(_, m)| !is_seen(m))
        .map(|(i, m)| (i, m.day))
        .collect();
    let mut trips: Vec<PlannedTrip> = group(&pairs, &existing_trips()?)
        .into_iter()
        .map(|g| PlannedTrip {
            name: g.name.clone(),
            start: ymd(g.start),
            end: ymd(g.end),
            photos: 0,
            videos: 0,
            bytes: 0,
            already: 0,
            joins: g.joins.clone(),
        })
        .collect();
    let mut already = 0;
    for m in &files {
        let day = ymd(m.day);
        // `YYYY-MM-DD` strings sort as the days do
        let Some(t) = trips
            .iter_mut()
            .find(|t| (t.start.as_str()..=t.end.as_str()).contains(&day.as_str()))
        else {
            already += 1; // only an already-imported file can fall outside every group
            continue;
        };
        if m.video {
            t.videos += 1;
        } else {
            t.photos += 1;
        }
        t.bytes += m.bytes;
        if is_seen(m) {
            t.already += 1;
        }
    }
    Ok(TripPlan {
        src: src.to_path_buf(),
        default_root: default_root(),
        trips,
        already,
        left_out,
    })
}

/// One selected trip after `import`.
#[derive(Debug, Serialize)]
pub struct TripImport {
    pub name: String,
    pub dir: PathBuf,
    /// The v1 import report; `already_imported` includes files imported under another shoot.
    pub report: ImportReport,
    /// Every file of the trip is in (not cancelled before or during it).
    pub complete: bool,
}

#[derive(Debug, Serialize)]
pub struct TripsReport {
    pub trips: Vec<TripImport>,
    pub cancelled: bool,
    /// Files on the whole card rawflow cannot import, by lower-case extension (each trip's own report has none).
    pub left_out: BTreeMap<String, u64>,
}

/// `root` is absolute and is neither `src` nor inside it (trips are never written onto the card).
/// Both sides are compared resolved (`/var` is `/private/var` on macOS); a part of `root` that
/// does not exist yet is joined to its deepest existing folder.
fn check_root(src: &Path, root: &Path) -> Result<(), TripError> {
    if !root.is_absolute() {
        return Err(TripError::Arg {
            why: format!(
                "the folder for trips must be an absolute path, not {}",
                root.display()
            ),
        });
    }
    let mut base = root;
    let mut rest = Vec::new();
    let resolved = loop {
        if let Ok(c) = std::fs::canonicalize(base) {
            break c;
        }
        match (base.parent(), base.file_name()) {
            (Some(p), Some(n)) => {
                rest.push(n);
                base = p;
            }
            _ => break base.to_path_buf(),
        }
    };
    let root_res = rest.iter().rev().fold(resolved, |a, n| a.join(n));
    let src_abs = std::path::absolute(src)?;
    let src_res = std::fs::canonicalize(src).unwrap_or_else(|_| src_abs.clone());
    if root_res.starts_with(&src_res) || root.starts_with(&src_abs) {
        return Err(TripError::Arg {
            why: format!(
                "the folder for trips {} is on the card ({}); choose a folder outside it",
                root.display(),
                src.display()
            ),
        });
    }
    Ok(())
}

/// §3.2 item 2: copy each selected trip's files into its shoot. A name that is an existing
/// shoot adds to it (in its own folder); a new name makes `<root>/<name>/` and its index.
/// `root` must be absolute and outside `src`. Selections sharing a name are one trip; a file two
/// names' days both hold goes to the first. A file another shoot already holds is skipped: one
/// with the same name and size is hashed and skipped only when its BLAKE3 matches (§3.1 item 5).
/// Progress runs once over the files actually copied (or found in place), from 0 to the total.
/// Fails before anything is written when a volume lacks the space for all of it.
pub fn import(
    src: &Path,
    root: &Path,
    sels: &[TripSel],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<TripsReport, TripError> {
    import_steps(src, root, sels, progress, &|_, _, _| {}, cancel)
}

/// `import` that also says when each photo is copied and when its copy is checked. A photo another trip holds is
/// `Already` when its trip's turn comes.
pub fn import_steps(
    src: &Path,
    root: &Path,
    sels: &[TripSel],
    progress: &dyn Fn(Progress),
    on_file: OnFile,
    cancel: &AtomicBool,
) -> Result<TripsReport, TripError> {
    // name → day ranges, in first-seen order
    let mut order: Vec<String> = Vec::new();
    let mut ranges: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
    for s in sels {
        check_name(&s.name)?;
        let day = |d: &str| {
            day_number(d)
                .filter(|_| d.len() == 10)
                .ok_or_else(|| TripError::Arg {
                    why: format!("bad date {d:?} (use YYYY-MM-DD)"),
                })
        };
        let (a, b) = (day(&s.start)?, day(&s.end)?);
        if b < a {
            return Err(TripError::Arg {
                why: format!("trip {:?} ends before it starts", s.name),
            });
        }
        if !ranges.contains_key(&s.name) {
            order.push(s.name.clone());
        }
        ranges.entry(s.name.clone()).or_default().push((a, b));
    }
    check_root(src, root)?;
    // Every check before anything is written: a new trip never lands on a taken folder.
    let mut dirs = Vec::new();
    for name in &order {
        let dir = if exists(name) {
            dir_of(name)
        } else {
            let d = root.join(name);
            if d.exists() {
                return Err(TripError::Exists { name: name.clone() });
            }
            d
        };
        dirs.push(dir);
    }
    let (files, left_out) = media(src)?;
    let in_trip = |name: &str, m: &Media| {
        ranges
            .get(name)
            .is_some_and(|rs| rs.iter().any(|(a, b)| (*a..=*b).contains(&m.day)))
    };
    // What each trip copies, decided before anything is copied (so progress knows its total):
    // `mine` is every file in the trip's days, `take` those not held by another shoot and not
    // already claimed by an earlier name of this import.
    let mut claimed: HashSet<&Path> = HashSet::new();
    // `held`: the photos another shoot holds
    let mut work: Vec<(Vec<&Media>, HashSet<&Path>, Vec<&Path>)> = Vec::new();
    for name in &order {
        let elsewhere = imported_except(Some(name))?;
        let mine: Vec<&Media> = files.iter().filter(|m| in_trip(name, m)).collect();
        let (mut take, mut held) = (HashSet::new(), Vec::new());
        for m in &mine {
            if claimed.contains(m.path.as_path()) {
                continue;
            }
            let key = (file_name(&m.path.display().to_string()), m.size);
            if !same_as_known(m, elsewhere.get(&key))? {
                take.insert(m.path.as_path());
            } else if !m.video {
                held.push(m.path.as_path());
            }
        }
        claimed.extend(mine.iter().map(|m| m.path.as_path()));
        work.push((mine, take, held));
    }
    let mut needs = Vec::new();
    for (dir, (mine, take, _)) in dirs.iter().zip(&work) {
        let photos = mine
            .iter()
            .filter(|m| !m.video && take.contains(m.path.as_path()))
            .map(|m| (m.path.as_path(), m.jpg.as_deref()));
        needs.push((dir.clone(), shoot::bytes_to_copy(dir, photos)?));
    }
    shoot::check_space(&needs)?;
    let grand: u64 = work
        .iter()
        .map(|(mine, take, _)| {
            mine.iter()
                .filter(|m| !m.video && take.contains(m.path.as_path()))
                .count() as u64
        })
        .sum();
    let mut base = 0u64;
    let mut rep = TripsReport {
        trips: Vec::new(),
        cancelled: false,
        left_out,
    };
    for ((name, dir), (mine, take, held)) in order.iter().zip(dirs).zip(work) {
        if rep.cancelled || cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            rep.trips.push(TripImport {
                name: name.clone(),
                dir,
                report: ImportReport {
                    shoot: name.clone(),
                    cancelled: true,
                    ..Default::default()
                },
                complete: false,
            });
            continue;
        }
        let skipped = |video: bool| {
            mine.iter()
                .filter(|m| m.video == video && !take.contains(m.path.as_path()))
                .count() as u64
        };
        for p in held {
            let step = FileStep {
                path: p.to_path_buf(),
                state: FileState::Already,
                hash: None,
                version: None,
                reason: None,
            };
            on_file(step, base, grand);
        }
        let dir = std::path::absolute(&dir)?;
        if take.is_empty() && !exists(name) {
            // nothing to copy: no empty trip (it would take joins and become the newest shoot)
            rep.trips.push(TripImport {
                name: name.clone(),
                dir,
                report: ImportReport {
                    shoot: name.clone(),
                    already_imported: skipped(false),
                    videos: skipped(true),
                    ..Default::default()
                },
                complete: true,
            });
            continue;
        }
        // The index first, then the folder: a folder without an index is never ours.
        std::fs::create_dir_all(shoot::data_dir())?;
        {
            let ix = Index::open(&shoot::index_path(name))?;
            ix.set_meta("dir", &dir.display().to_string())?;
        }
        let mut r = shoot::import_into(
            src,
            name,
            &dir,
            &|p| take.contains(p),
            &|p| {
                progress(Progress {
                    done: base + p.done,
                    total: grand,
                    current: p.current,
                })
            },
            &|step, done, _| on_file(step, base + done, grand),
            cancel,
        )?;
        base += mine
            .iter()
            .filter(|m| !m.video && take.contains(m.path.as_path()))
            .count() as u64;
        r.already_imported += skipped(false);
        r.videos += skipped(true);
        // the last day of the files this shoot holds (copied now or before), once all are in
        let last = mine
            .iter()
            .filter(|m| take.contains(m.path.as_path()))
            .map(|m| m.day)
            .max();
        if let (Some(last), false) = (last, r.cancelled) {
            let ix = Index::open(&shoot::index_path(name))?;
            let had = ix.meta("last_day")?.and_then(|d| day_number(&d));
            ix.set_meta("last_day", &ymd(had.map_or(last, |h| h.max(last))))?;
        }
        rep.cancelled = r.cancelled;
        rep.trips.push(TripImport {
            name: name.clone(),
            dir,
            complete: !r.cancelled,
            report: r,
        });
    }
    Ok(rep)
}

// ---------- list, rename (§3.3) ----------

/// A trip and the library folder that shows it (`None` when it is not one, e.g. inside an added folder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Trip {
    pub name: String,
    pub dir: PathBuf,
    pub folder: Option<FolderId>,
    /// Filled by `list_status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub status: Option<TripStatus>,
}

/// Every trip (shoot), with its folder and the library folder that is exactly that folder.
pub fn list(lib: &Library) -> Result<Vec<Trip>, TripError> {
    let folders = lib.folders()?;
    let mut out = Vec::new();
    for name in shoot_names()? {
        let dir = dir_of(&name);
        let canon = std::fs::canonicalize(&dir).ok();
        let folder = folders
            .iter()
            .find(|f| Some(&f.path) == canon.as_ref())
            .map(|f| f.id);
        out.push(Trip {
            name,
            dir,
            folder,
            status: None,
        });
    }
    Ok(out)
}

fn index_files(name: &str) -> [PathBuf; 3] {
    let p = shoot::index_path(name);
    let s = p.display().to_string();
    [
        p,
        PathBuf::from(format!("{s}-wal")),
        PathBuf::from(format!("{s}-shm")),
    ]
}

/// Move the index of `old` to `new` (after a checkpoint), each file only if it is there.
fn move_index(old: &str, new: &str) -> Result<(), TripError> {
    {
        let ix = Index::open(&shoot::index_path(old))?;
        ix.checkpoint()?;
    }
    let target = shoot::index_path(new);
    if target.exists() {
        return Err(TripError::Exists { name: new.into() });
    }
    for (a, b) in index_files(old).iter().zip(index_files(new).iter()) {
        if a.exists() {
            std::fs::rename(a, b)?;
        }
    }
    Ok(())
}

/// A rename in progress, kept in the trip's index (whichever name it has) under [`RENAME_KEY`]
/// from before the folder moves until the last step: `rename(from, to)` again finishes it.
#[derive(Debug, Serialize, Deserialize)]
struct RenameMark {
    from: String,
    to: String,
    /// The trip's folder before the rename.
    dir: PathBuf,
}

const RENAME_KEY: &str = "rename_to";

fn rename_mark(name: &str) -> Result<Option<RenameMark>, TripError> {
    if !exists(name) {
        return Ok(None);
    }
    peek(name)?
        .meta
        .get(RENAME_KEY)
        .map(|v| serde_json::from_str(v).map_err(io))
        .transpose()
}

/// The library folder that is exactly `dir`, also after `dir` was moved away (matched through
/// its resolved parent then).
fn folder_at(lib: &Library, dir: &Path) -> Result<Option<FolderId>, TripError> {
    if dir.exists() {
        return folder_exactly(lib, dir);
    }
    let (Some(parent), Some(n)) = (dir.parent(), dir.file_name()) else {
        return Ok(None);
    };
    let Ok(canon) = std::fs::canonicalize(parent) else {
        return Ok(None);
    };
    let want = canon.join(n);
    Ok(lib
        .folders()?
        .into_iter()
        .find(|f| f.path == want)
        .map(|f| f.id))
}

/// §3.3: rename trip `old` to `new`: folder, index, saved plans, library folder. Edits, ratings
/// and flags are keyed by hash and survive; backup rows keep their `remote_path`.
///
/// Crash-safe: a marker naming `new` goes into the index before the folder moves and is cleared
/// last. A stop at any point is finished by calling `rename(old, new)` again (another `new` is
/// refused until then). An error before the index is renamed puts the folder and index back.
/// Once the index carries the new name the rename has happened: saved plans and the library
/// are then tidied best-effort (a failure is logged, never an `Err`).
pub fn rename(lib: &Library, old: &str, new: &str) -> Result<Trip, TripError> {
    check_component(old)?;
    check_name(new)?;
    let mark = match rename_mark(old)? {
        Some(m) if m.from == old && m.to == new => Some(m),
        Some(m) => {
            return Err(TripError::Arg {
                why: format!(
                    "the rename of {} to {} stopped part-way; rename {} to {} again to finish it",
                    m.from, m.to, m.from, m.to
                ),
            })
        }
        None if exists(old) => None,
        None => {
            // the index already has the new name: only the tidying is left
            return match rename_mark(new)? {
                Some(m) if m.from == old && m.to == new => {
                    let new_dir = new_dir_of(&m.dir, new)?;
                    Ok(finish_rename(lib, old, new, &m.dir, &new_dir))
                }
                _ => Err(TripError::Unknown { name: old.into() }),
            };
        }
    };
    let resume = mark.is_some();
    let old_dir = match mark {
        Some(m) => m.dir,
        None => std::path::absolute(dir_of(old))?,
    };
    let new_dir = new_dir_of(&old_dir, new)?;
    if old == new || exists(new) || (!resume && new_dir.exists()) {
        return Err(TripError::Exists { name: new.into() });
    }
    if old_dir.exists() && new_dir.exists() {
        return Err(TripError::Exists { name: new.into() });
    }
    if !resume {
        let m = RenameMark {
            from: old.into(),
            to: new.into(),
            dir: old_dir.clone(),
        };
        Index::open(&shoot::index_path(old))?.set_meta(RENAME_KEY, &json!(m).to_string())?;
    }
    let clear_mark = || {
        if let Ok(ix) = Index::open(&shoot::index_path(old)) {
            let _ = ix.del_meta(RENAME_KEY);
        }
    };
    let moved = if old_dir.exists() {
        if let Err(e) = std::fs::rename(&old_dir, &new_dir) {
            clear_mark(); // nothing else changed
            return Err(e.into());
        }
        true
    } else {
        new_dir.exists() // moved before a stop (or the trip never had a folder)
    };
    // a stop here (a kill) leaves the marker: `rename(old, new)` again finishes
    failpoint!(
        "trips.rename.after_move",
        io("failpoint trips.rename.after_move")
    );
    let (op, np) = (with_sep(&old_dir), with_sep(&new_dir));
    let rest = (|| -> Result<(), TripError> {
        {
            let mut ix = Index::open(&shoot::index_path(old))?;
            ix.rewrite_dir(&op, &np, &new_dir.display().to_string())?;
        }
        failpoint!(
            "trips.rename.after_index",
            io("failpoint trips.rename.after_index")
        );
        move_index(old, new)
    })();
    if let Err(e) = rest {
        // Put things back: the index (whichever name it has now), then the folder.
        let mut back = true;
        if exists(new) && !exists(old) {
            back &= move_index(new, old).is_ok();
        }
        back &= Index::open(&shoot::index_path(old))
            .and_then(|mut ix| ix.rewrite_dir(&np, &op, &old_dir.display().to_string()))
            .is_ok();
        if moved {
            back &= std::fs::rename(&new_dir, &old_dir).is_ok();
        }
        if back {
            clear_mark();
        }
        return Err(e);
    }
    Ok(finish_rename(lib, old, new, &old_dir, &new_dir))
}

fn new_dir_of(old_dir: &Path, new: &str) -> Result<PathBuf, TripError> {
    let parent = old_dir
        .parent()
        .ok_or_else(|| io(format!("{} has no parent folder", old_dir.display())))?;
    Ok(parent.join(new))
}

/// The rename's steps after the index carries the new name; each failure is logged only.
fn finish_rename(lib: &Library, old: &str, new: &str, old_dir: &Path, new_dir: &Path) -> Trip {
    // index files a stop left under the old name (the main file moves first)
    for (a, b) in index_files(old).iter().zip(index_files(new).iter()) {
        if a.exists() && !b.exists() {
            if let Err(e) = std::fs::rename(a, b) {
                log::warn!("rename {old} → {new}: moving {}: {e}", a.display());
            }
        }
    }
    if let Err(e) = freecard::delete_plans(old) {
        log::warn!("rename {old} → {new}: deleting saved free-card plans: {e}");
    }
    if let Err(e) = lib.rename_runs(old, new) {
        log::warn!("rename {old} → {new}: carrying the backup log over: {e}");
    }
    match folder_at(lib, old_dir) {
        Ok(Some(id)) => {
            if let Err(e) = lib.remove_folder(id) {
                log::warn!("rename {old} → {new}: removing the old library folder: {e}");
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("rename {old} → {new}: finding the old library folder: {e}"),
    }
    let folder = match add_and_scan(lib, new_dir) {
        Ok(id) => Some(id),
        Err(e) => {
            log::warn!("rename {old} → {new}: adding the new library folder: {e}");
            None
        }
    };
    if let Err(e) = Index::open(&shoot::index_path(new)).and_then(|ix| ix.del_meta(RENAME_KEY)) {
        log::warn!("rename {old} → {new}: clearing the rename marker: {e}");
    }
    Trip {
        name: new.into(),
        dir: new_dir.to_path_buf(),
        folder: folder.filter(|f| folder_exactly(lib, new_dir).ok().flatten() == Some(*f)),
        status: None,
    }
}

// ---------- merge (§3.4) ----------

/// What `merge_apply` would move. `resume`: an earlier apply stopped part-way; this finishes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergePlan {
    pub from: String,
    pub into: String,
    /// Paths relative to `from`'s folder, sorted.
    pub files: Vec<String>,
    pub photos: u64,
    pub bytes: u64,
    pub resume: bool,
}

/// Every file under `dir` (dot files too), relative with `/`, sorted. Missing dir → empty.
fn rel_files(dir: &Path) -> Result<Vec<String>, TripError> {
    fn go(root: &Path, d: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for e in std::fs::read_dir(d)? {
            let e = e?;
            let p = e.path();
            if e.file_type()?.is_dir() {
                go(root, &p, out)?;
            } else if let Ok(r) = p.strip_prefix(root) {
                out.push(
                    r.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if dir.is_dir() {
        go(dir, dir, &mut out)?;
    }
    out.sort();
    Ok(out)
}

fn is_dot(rel: &str) -> bool {
    rel.split('/').any(|c| c.starts_with('.'))
}

const MERGE_KEY: &str = "merge_into";

/// §3.4 step 1: what moves from `from` into `into`. Refuses with `E_TRIP_COLLISION` when a
/// photo id or a file name (case-insensitive) is in both; nothing is written. On a resume (an
/// earlier apply stopped part-way) the one exception is what that apply already did: an id whose
/// row in `into` has the same BLAKE3 (its rows were copied), and a file at the same path in both
/// folders with the same content (a copy that finished before the stop).
pub fn merge_plan(from: &str, into: &str) -> Result<MergePlan, TripError> {
    check_component(from)?;
    check_component(into)?;
    if from == into {
        return Err(TripError::Arg {
            why: "a trip cannot be merged into itself".into(),
        });
    }
    for n in [from, into] {
        if !exists(n) {
            return Err(TripError::Unknown { name: n.into() });
        }
    }
    let (pf, pi) = (peek(from)?, peek(into)?);
    let resume = match pf.meta.get(MERGE_KEY) {
        Some(t) if t == into => true,
        Some(t) => {
            return Err(TripError::Arg {
                why: format!("{from} is part-way through a merge into {t}; finish that first"),
            })
        }
        None => false,
    };
    let (from_dir, into_dir) = (dir_of(from), dir_of(into));
    let files = rel_files(&from_dir)?;
    // photo ids: the first `ids.len()` hashes are the photos'
    let into_ids: HashMap<&String, Option<&String>> = pi
        .ids
        .iter()
        .zip(pi.hashes.iter().map(Option::as_ref))
        .collect();
    let mut names: BTreeSet<String> = BTreeSet::new();
    for (id, h) in pf.ids.iter().zip(pf.hashes.iter().map(Option::as_ref)) {
        if let Some(theirs) = into_ids.get(id) {
            if !(resume && h.is_some() && *theirs == h) {
                names.insert(id.clone());
            }
        }
    }
    // Two cards mounted at the same path: videos and backups are kept by card path, so one file's would count for the
    // other. On a resume `into` holds copies of `from`'s rows, where a backup of either trip since may have added a
    // video's hash.
    let into_files: HashMap<&String, (u64, &Option<String>)> = pi
        .files
        .iter()
        .zip(&pi.hashes)
        .map(|((src, size), h)| (src, (*size, h)))
        .collect();
    for ((src, size), h) in pf.files.iter().zip(&pf.hashes) {
        let same = |(s, theirs): &(u64, &Option<String>)| {
            s == size && (*theirs == h || (resume && (h.is_none() || theirs.is_none())))
        };
        if into_files.get(src).is_some_and(|t| !same(t)) {
            names.insert(file_name(src));
        }
    }
    let there: HashMap<String, String> = rel_files(&into_dir)?
        .into_iter()
        .map(|r| (r.to_lowercase(), r))
        .collect();
    for r in files.iter().filter(|r| !is_dot(r)) {
        let Some(t) = there.get(&r.to_lowercase()) else {
            continue;
        };
        let done_before = resume
            && t == r
            && shoot::hash_file(&from_dir.join(r))? == shoot::hash_file(&into_dir.join(t))?;
        if !done_before {
            names.insert(r.clone());
        }
    }
    if !names.is_empty() {
        return Err(TripError::Collision {
            names: names.into_iter().collect(),
        });
    }
    let mut bytes = 0;
    for r in &files {
        bytes += std::fs::metadata(from_dir.join(r)).map_or(0, |m| m.len());
    }
    Ok(MergePlan {
        from: from.into(),
        into: into.into(),
        photos: pf.ids.len() as u64,
        files,
        bytes,
        resume,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergeReport {
    pub from: String,
    pub into: String,
    pub moved: u64,
    pub photos: u64,
    /// `into`'s folder and the library folder that is exactly it.
    pub dir: PathBuf,
    pub folder: Option<FolderId>,
    /// Files left in `from`'s folder because `into` already had one with that name (only dot
    /// files such as `.DS_Store` can get here); the folder stays when this is not empty.
    pub left_behind: Vec<String>,
}

/// Move one file; never overwrites. Already at `dst` with the same content → the source goes.
fn move_file(src: &Path, dst: &Path, want: Option<&str>) -> Result<bool, TripError> {
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p)?;
    }
    if dst.exists() {
        if shoot::hash_file(src)? == shoot::hash_file(dst)? {
            std::fs::remove_file(src)?; // a copy that finished before a stop
            return Ok(true);
        }
        return Ok(false);
    }
    if std::fs::rename(src, dst).is_ok() {
        return Ok(true);
    }
    // Another volume: copy, verify against the index, then delete the source.
    let (h, _) = shoot::copy_verified(src, dst)?;
    if want.is_some_and(|w| w != h) {
        std::fs::remove_file(dst)?; // our own copy
        return Err(io(format!(
            "{} does not match its import hash; nothing was deleted",
            src.display()
        )));
    }
    std::fs::remove_file(src)?;
    Ok(true)
}

/// §3.4 step 2: move every file of `from` into `into`, carry its index rows over (backup rows
/// unchanged), then delete `from`'s index, folder and plans and update the library. A stop
/// part-way leaves each file in one of the two folders; running it again finishes.
pub fn merge_apply(lib: &Library, from: &str, into: &str) -> Result<MergeReport, TripError> {
    let plan = merge_plan(from, into)?;
    let from_dir = std::path::absolute(dir_of(from))?;
    let into_dir = std::path::absolute(dir_of(into))?;
    let from_folder = folder_exactly(lib, &from_dir)?;
    {
        let fix = Index::open(&shoot::index_path(from))?;
        fix.set_meta(MERGE_KEY, into)?;
        fix.checkpoint()?;
        // `merge_plan` above refused any photo id in both trips unless it is the same photo
        // (same BLAKE3) copied by an earlier run, so `INSERT OR IGNORE` drops no row of `from`.
        let iix = Index::open(&shoot::index_path(into))?;
        iix.copy_rows_from(
            &shoot::index_path(from),
            &with_sep(&from_dir),
            &with_sep(&into_dir),
        )?;
    }
    // import hashes by file name, to verify a copy across volumes
    let mut want: HashMap<String, String> = HashMap::new();
    for p in Index::open(&shoot::index_path(from))?.all()? {
        want.insert(file_name(&p.cache_path), p.blake3.clone());
        if let Some(j) = &p.jpg_blake3 {
            want.insert(file_name(&p.jpg_path().display().to_string()), j.clone());
        }
    }
    let mut moved = 0;
    let mut left_behind = Vec::new();
    for r in rel_files(&from_dir)? {
        let src = from_dir.join(&r);
        let ok = move_file(
            &src,
            &into_dir.join(&r),
            want.get(&file_name(&r)).map(|s| s.as_str()),
        )?;
        if ok {
            moved += 1;
        } else if is_dot(&r) {
            left_behind.push(r);
        } else {
            return Err(TripError::Collision { names: vec![r] });
        }
        failpoint!("trips.merge.mid", io("failpoint trips.merge.mid"));
    }
    {
        let (pf, pi) = (peek(from)?, peek(into)?);
        let last = [last_day(from, &pf), last_day(into, &pi)]
            .into_iter()
            .flatten()
            .max();
        if let Some(d) = last {
            Index::open(&shoot::index_path(into))?.set_meta("last_day", &ymd(d))?;
        }
    }
    // Every file and row is in `into` now. The tidying (plans, library, the empty folder) is
    // logged on failure, never an `Err`; `from`'s index goes last, so a stop before then is
    // finished by a re-run.
    if let Err(e) = freecard::delete_plans(from) {
        log::warn!("merge {from} → {into}: deleting saved free-card plans: {e}");
    }
    if let Err(e) = lib.rename_runs(from, into) {
        log::warn!("merge {from} → {into}: carrying the backup log over: {e}");
    }
    if let Some(id) = from_folder {
        if let Err(e) = lib.remove_folder(id) {
            log::warn!("merge {from} → {into}: removing the library folder: {e}");
        }
    }
    let folder = match add_and_scan(lib, &into_dir) {
        Ok(id) => Some(id),
        Err(e) => {
            log::warn!("merge {from} → {into}: rescanning the library folder: {e}");
            None
        }
    };
    if left_behind.is_empty() && from_dir.is_dir() {
        if let Err(e) = remove_empty_dirs(&from_dir) {
            log::warn!(
                "merge {from} → {into}: removing the folder {}: {e}",
                from_dir.display()
            );
        }
    }
    for f in index_files(from) {
        if f.exists() {
            std::fs::remove_file(f)?;
        }
    }
    Ok(MergeReport {
        from: from.into(),
        into: into.into(),
        moved,
        photos: plan.photos,
        dir: into_dir.clone(),
        folder: folder.filter(|f| folder_exactly(lib, &into_dir).ok().flatten() == Some(*f)),
        left_behind,
    })
}

/// `dir` and its empty sub-folders, deepest first; `remove_dir` never deletes a file.
fn remove_empty_dirs(dir: &Path) -> std::io::Result<()> {
    let mut dirs = Vec::new();
    collect_dirs(dir, &mut dirs)?;
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        std::fs::remove_dir(&d)?;
    }
    std::fs::remove_dir(dir)
}

fn collect_dirs(d: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(d)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            out.push(e.path());
            collect_dirs(&e.path(), out)?;
        }
    }
    Ok(())
}

// ---------- card steps over several trips (§3.5) ----------

/// The shoots to act on: `shoots`, or the newest shoot when empty (the old `shoot` field).
fn resolve(shoots: &[String]) -> Result<Vec<String>, TripError> {
    if shoots.is_empty() {
        return Ok(vec![shoot::open_shoot(None)?.0]);
    }
    for s in shoots {
        check_component(s)?;
        if !exists(s) {
            return Err(TripError::Unknown { name: s.clone() });
        }
    }
    Ok(shoots.to_vec())
}

fn open(s: &str) -> Result<Index, TripError> {
    Ok(shoot::open_shoot(Some(s))?.1)
}

/// `cull::suggest` over every photo of each shoot; the reports summed and concatenated.
/// Cancelled → `cancelled: true` with `photos`, `tags` and `bursts` empty, as `cull::suggest`
/// reports a cancel (nothing decided); the shoots finished before the cancel keep the
/// suggestions `suggest` stored for them, and `measured`/`failed` count every shoot's work.
pub fn cull_all(
    shoots: &[String],
    jobs: usize,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<SuggestReport, TripError> {
    let ixs: Vec<Index> = resolve(shoots)?
        .iter()
        .map(|s| open(s))
        .collect::<Result<_, _>>()?;
    let mut sizes = Vec::new();
    for ix in &ixs {
        let n = ix
            .all()?
            .iter()
            .filter(|p| crate::cull::measurable(p))
            .count();
        sizes.push(n as u64);
    }
    let grand: u64 = sizes.iter().sum();
    let mut out: Option<SuggestReport> = None;
    let mut base = 0u64;
    for (ix, n) in ixs.iter().zip(sizes) {
        let r = crate::cull::suggest(
            ix,
            &[],
            jobs,
            &|p| {
                progress(Progress {
                    done: base + p.done,
                    total: grand,
                    current: p.current,
                })
            },
            cancel,
        )?;
        base += n;
        let stop = r.cancelled;
        out = Some(sum_cull(out, r));
        if stop {
            break;
        }
    }
    out.ok_or_else(|| io("no shoot to cull"))
}

/// `r` added to the running sum `acc` of `cull_all`; a cancelled sum decides nothing.
fn sum_cull(acc: Option<SuggestReport>, r: SuggestReport) -> SuggestReport {
    let mut a = match acc {
        None => r,
        Some(mut a) => {
            a.measured += r.measured;
            a.skipped += r.skipped;
            a.failed.extend(r.failed);
            for (k, v) in r.tags {
                *a.tags.entry(k).or_default() += v;
            }
            a.bursts += r.bursts;
            a.animals_model |= r.animals_model;
            a.photos.extend(r.photos);
            a.cancelled |= r.cancelled;
            a
        }
    };
    if a.cancelled {
        a.photos.clear();
        a.tags.clear();
        a.bursts = 0;
    }
    a
}

/// `backup::plan` per shoot, summed; `dest` lists each shoot's destination folder.
pub fn backup_plan_all(shoots: &[String], dest: &Dest, o: &Opts) -> Result<BackupPlan, TripError> {
    let mut out = BackupPlan::default();
    let mut dests = Vec::new();
    for s in resolve(shoots)? {
        let p = backup::plan(&open(&s)?, &s, dest, o)?;
        dests.push(p.dest);
        out.selected += p.selected;
        out.bytes += p.bytes;
        out.rejects_left_out += p.rejects_left_out;
        out.videos_left_out += p.videos_left_out;
        out.already_verified += p.already_verified;
        out.files.extend(p.files);
    }
    out.dest = dests.join(", ");
    Ok(out)
}

/// `backup::run` per shoot (`<dest>/<trip>/…`), summed. The card layout backup runs once per
/// card (the first shoot of each `card_root` with a file still on it), counting every trip's files as tracked.
pub fn backup_all(
    shoots: &[String],
    dest: &Dest,
    o: &Opts,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Report, TripError> {
    let names = resolve(shoots)?;
    let ixs: Vec<Index> = names.iter().map(|s| open(s)).collect::<Result<_, _>>()?;
    // the work of each run, as each run counts it, so progress runs once from 0 to the total
    let mut totals = Vec::new();
    for (s, ix) in names.iter().zip(&ixs) {
        let p = backup::plan(ix, s, dest, o)?;
        totals.push(match dest {
            Dest::Remote(_) => p.selected - p.already_verified,
            Dest::Local(_) => p.selected,
        });
    }
    let grand: u64 = totals.iter().sum();
    let mut out = Report::default();
    let mut dests = Vec::new();
    let mut base = 0u64;
    for ((s, ix), n) in names.iter().zip(&ixs).zip(totals) {
        let tick = |p: Progress| {
            progress(Progress {
                done: base + p.done,
                total: grand,
                current: p.current,
            })
        };
        let r = match dest {
            Dest::Remote(rm) => backup::backup_rclone_files(ix, s, rm, o, &tick, cancel, false)?,
            Dest::Local(d) => backup::backup_local_with(ix, s, d, o, &tick, cancel)?,
        };
        base += n;
        dests.push(r.dest);
        out.method = out.method.or(r.method);
        out.selected += r.selected;
        out.bytes += r.bytes;
        out.verified += r.verified;
        out.already_verified += r.already_verified;
        out.failed.extend(r.failed);
        if r.cancelled {
            out.cancelled = true;
            break;
        }
    }
    out.dest = dests.join(", ");
    if !out.cancelled {
        let mut cards: BTreeMap<String, Vec<(&Index, &String)>> = BTreeMap::new();
        for (ix, s) in ixs.iter().zip(&names) {
            let root = ix.meta("card_root")?.unwrap_or_default();
            cards.entry(root).or_default().push((ix, s));
        }
        let mut layouts = Vec::new();
        for shoots in cards.into_values() {
            for (ix, s) in shoots {
                if let Some(l) = crate::card::backup_layout(ix, s, dest, out.method)? {
                    out.failed.extend(l.failed.iter().cloned());
                    layouts.push(l);
                    break;
                }
            }
        }
        out.layout = layouts.into_iter().reduce(|mut a, b| {
            a.card_root = format!("{}, {}", a.card_root, b.card_root);
            a.manifest_files += b.manifest_files;
            a.extra_files += b.extra_files;
            a.extra_verified += b.extra_verified;
            a.failed.extend(b.failed);
            a
        });
    }
    Ok(out)
}

/// Separator of the plan ids in a plan over several shoots.
pub const PLAN_ID_SEP: char = '+';

/// `freecard::plan` per shoot (each saved as today), returned as one plan: `id` is the shoot
/// plans' ids joined with `+`, `shoot` their names joined with ", ", files and skips concatenated.
pub fn free_plan_all(shoots: &[String], rejects_without_backup: bool) -> Result<Plan, TripError> {
    let mut plans = Vec::new();
    for s in resolve(shoots)? {
        plans.push(freecard::plan(&open(&s)?, &s, rejects_without_backup)?);
    }
    let mut it = plans.into_iter();
    let first = it.next().ok_or_else(|| io("no shoot to free"))?;
    Ok(it.fold(first, |mut a, b| {
        a.id = format!("{}{PLAN_ID_SEP}{}", a.id, b.id);
        a.shoot = format!("{}, {}", a.shoot, b.shoot);
        a.files.extend(b.files);
        a.bytes += b.bytes;
        a.skipped.extend(b.skipped);
        a
    }))
}

/// Nothing is left to free because every trip's card was freed, not because something is missing.
pub fn freed(shoots: &[String], plan: &Plan) -> Result<bool, TripError> {
    if !plan.files.is_empty() {
        return Ok(false);
    }
    for s in resolve(shoots)? {
        let ix = open(&s)?;
        if !freecard::freed(&ix, &backup::card_files(&ix)?)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Apply the plan(s) of `free_plan_all`'s `id`: each shoot's plan with `freecard::apply_with`
/// (its precheck inside, as today). Refused (`Err`) only when every plan was refused; a plan
/// refused while another deleted files puts its problems in `errors`.
pub fn free_apply_all(
    id: &str,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Result<Outcome, Vec<Skip>>, TripError> {
    let plans: Vec<Plan> = id
        .split(PLAN_ID_SEP)
        .map(freecard::load)
        .collect::<Result<_, _>>()?;
    let grand: u64 = plans.iter().map(|p| p.files.len() as u64).sum();
    let mut out = Outcome {
        plan: id.into(),
        deleted: Vec::new(),
        bytes: 0,
        errors: Vec::new(),
        cancelled: false,
    };
    let mut refused = Vec::new();
    let mut applied = 0;
    let mut base = 0u64;
    for p in &plans {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        let ix = open(&p.shoot)?;
        let r = freecard::apply_with(
            &ix,
            p,
            &|q| {
                progress(Progress {
                    done: base + q.done,
                    total: grand,
                    current: q.current,
                })
            },
            cancel,
        )?;
        base += p.files.len() as u64;
        match r {
            Ok(o) => {
                applied += 1;
                out.deleted.extend(o.deleted);
                out.bytes += o.bytes;
                out.errors.extend(o.errors);
                out.cancelled |= o.cancelled;
            }
            Err(problems) => refused.extend(problems),
        }
    }
    if applied == 0 && !refused.is_empty() {
        return Ok(Err(refused));
    }
    out.errors.extend(refused);
    Ok(Ok(out))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn d(s: &str) -> i64 {
        day_number(s).unwrap()
    }

    fn names<T>(gs: &[Group<T>]) -> Vec<(String, Option<String>)> {
        gs.iter()
            .map(|g| (g.name.clone(), g.joins.clone()))
            .collect()
    }

    fn row(name: &str, photos: u64, already: u64) -> TripRow {
        TripRow {
            name: name.into(),
            start: "2026-12-09".into(),
            end: "2026-12-10".into(),
            photos,
            videos: 1,
            bytes: 10,
            already,
            joins: None,
            include: true,
        }
    }

    #[test]
    fn row_tags() {
        let existing = vec!["Alps".to_string()];
        assert_eq!(
            row_tag(&row("Alps", 2, 3), &existing),
            RowTag::AlreadyImported
        );
        assert_eq!(
            row_tag(&row(" Alps ", 2, 0), &existing),
            RowTag::AddsToExisting
        );
        let mut joined = row("Other", 2, 0);
        joined.joins = Some("Other".into());
        assert_eq!(row_tag(&joined, &existing), RowTag::AddsToExisting);
        assert_eq!(row_tag(&row("Fresh", 2, 0), &existing), RowTag::NewTrip);
    }

    #[test]
    fn merge_next_sums_and_ignores_out_of_range() {
        let mut a = row("A", 2, 1);
        a.include = false;
        let mut b = row("B", 3, 2);
        b.end = "2026-12-12".into();
        let mut rows = vec![a, b];
        merge_next(&mut rows, 1);
        merge_next(&mut rows, 5);
        assert_eq!(rows.len(), 2);
        merge_next(&mut rows, 0);
        assert_eq!(rows.len(), 1);
        let m = &rows[0];
        assert_eq!(
            (m.name.as_str(), m.start.as_str(), m.end.as_str()),
            ("A", "2026-12-09", "2026-12-12")
        );
        assert_eq!((m.photos, m.videos, m.bytes, m.already), (5, 2, 20, 3));
        assert!(m.include);
    }

    #[test]
    fn selection_problems() {
        let mut rows = vec![row("A", 1, 0), row(" A ", 1, 0)];
        let p = selection_problem(&rows).unwrap();
        assert_eq!(
            (p.text.as_str(), p.alert),
            (
                "Two trips to import are named \"A\". Give one another name, or merge them.",
                true
            )
        );
        rows[1].name = "  ".into();
        let p = selection_problem(&rows).unwrap();
        assert_eq!(
            (p.text.as_str(), p.alert),
            ("Every trip to import needs a name.", true)
        );
        rows[1].name = "B".into();
        assert_eq!(selection_problem(&rows), None);
        assert_eq!(selection(&rows)[1].name, "B");
        rows.iter_mut().for_each(|r| r.include = false);
        let p = selection_problem(&rows).unwrap();
        assert_eq!(
            (p.text.as_str(), p.alert),
            ("Tick at least one trip to import.", false)
        );
    }

    #[test]
    fn day_numbers_round_trip_with_civil_date() {
        for z in [-1, 0, 1, 59, 365, 20_708, 30_000] {
            assert_eq!(day_number(&ymd(z)), Some(z));
        }
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2024-02-29T10:00:00"), Some(d("2024-03-01") - 1));
        assert_eq!(day_number("2023-02-29"), None);
        assert_eq!(day_number("2026-13-01"), None);
        assert_eq!(day_number("2026/01/01"), None);
    }

    #[test]
    fn s13_a1_gap_of_three_days_splits_two_does_not() {
        let files = [
            ("a", d("2026-09-01")),
            ("c", d("2026-09-03")), // 2 days after a: same trip
            ("b", d("2026-09-01")),
            ("e", d("2026-09-06")), // 3 days after c: new trip
            ("f", d("2026-09-06")),
        ];
        let gs = group(&files, &[]);
        assert_eq!(gs.len(), 2);
        assert_eq!(gs[0].files, ["a", "b", "c"]);
        assert_eq!((gs[0].start, gs[0].end), (d("2026-09-01"), d("2026-09-03")));
        assert_eq!(gs[1].files, ["e", "f"]);
        assert_eq!(
            names(&gs),
            [
                ("2026-09-01 to 09-03".to_string(), None),
                ("2026-09-06".to_string(), None)
            ]
        );
        assert!(group::<&str>(&[], &[]).is_empty());
    }

    #[test]
    fn s13_a1_joins_within_two_days_of_an_existing_trip() {
        let existing = [
            ("Lisbon".to_string(), d("2026-08-30")),
            ("Porto".to_string(), d("2026-08-31")),
            ("Old".to_string(), d("2026-08-01")),
        ];
        // 2026-09-02 is 2 days after Porto and 3 after Lisbon: Porto, the latest that qualifies
        let gs = group(&[(1, d("2026-09-02"))], &existing);
        assert_eq!(
            names(&gs),
            [("Porto".to_string(), Some("Porto".to_string()))]
        );
        // same day as a trip's last day joins it (0 days)
        let gs = group(&[(1, d("2026-08-31"))], &existing);
        assert_eq!(gs[0].joins.as_deref(), Some("Porto"));
        // 3 days after: a new trip; before the last day: no join either
        let gs = group(&[(1, d("2026-09-03")), (2, d("2026-08-20"))], &existing);
        assert_eq!(
            names(&gs),
            [
                ("2026-08-20".to_string(), None),
                ("2026-09-03".to_string(), None)
            ]
        );
    }

    #[test]
    fn s13_a1_names_and_name_end_days() {
        assert_eq!(
            proposed_name(d("2026-09-12"), d("2026-09-12")),
            "2026-09-12"
        );
        assert_eq!(
            proposed_name(d("2026-12-30"), d("2027-01-02")),
            "2026-12-30 to 01-02"
        );
        assert_eq!(name_end_day("2026-09-12"), Some(d("2026-09-12")));
        assert_eq!(name_end_day("2026-09-12 to 09-14"), Some(d("2026-09-14")));
        assert_eq!(name_end_day("2026-12-30 to 01-02"), Some(d("2027-01-02")));
        assert_eq!(name_end_day("Lisbon"), None);
        assert_eq!(name_end_day("2026-09-12 to 9-14"), None);
        assert_eq!(name_end_day("2026-09-12 Lisbon"), None);
        // a trip named by the script still takes joins through its name
        let gs = group(
            &[(1, d("2027-01-03"))],
            &[(
                "2026-12-30 to 01-02".to_string(),
                name_end_day("2026-12-30 to 01-02").unwrap(),
            )],
        );
        assert_eq!(gs[0].name, "2026-12-30 to 01-02");
    }

    fn report(id: &str, cancelled: bool) -> SuggestReport {
        SuggestReport {
            measured: 1,
            failed: Vec::new(),
            tags: [("ok".to_string(), 1)].into(),
            bursts: 1,
            animals_model: false,
            tuning: crate::cull::Tuning::default(),
            photos: vec![crate::cull::PhotoSuggestion {
                id: id.into(),
                blake3: "h".into(),
                path: "p".into(),
                suggestion: Default::default(),
            }],
            cancelled,
            skipped: 1,
        }
    }

    /// Finding 9: a cancel in a later shoot drops what the earlier shoots decided from the report.
    #[test]
    fn s13_a6_cull_sum_cancelled_decides_nothing() {
        let a = sum_cull(None, report("a", false));
        assert_eq!((a.photos.len(), a.bursts, a.tags.len()), (1, 1, 1));
        let b = sum_cull(Some(a), report("b", false));
        assert_eq!((b.photos.len(), b.bursts, b.measured), (2, 2, 2));
        let c = sum_cull(Some(b), report("c", true));
        assert!(c.cancelled);
        assert!(c.photos.is_empty() && c.tags.is_empty());
        assert_eq!((c.bursts, c.measured, c.skipped), (0, 3, 3));
    }

    #[test]
    fn trip_names_are_one_path_component() {
        for bad in [
            "", " ", ".hidden", "..", "a/b", "a\\b", "a\0b", "Exports", "exports", "EXPORTS",
            " Lisbon", "Lisbon ", "Lisbon\t",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        assert!(check_name("2026-09-12 to 09-14").is_ok());
        assert!(check_name("Lisbon").is_ok());
    }
}
