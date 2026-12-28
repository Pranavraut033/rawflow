// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 library (S01 §3.4–3.5, S04 §3): `library.db`, folders, scan, hashing, query, thumbnails, state, exports.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{implicit, EditDoc, EditError, Loaded};
use crate::export::{ExportFormat, MetadataMode};
use crate::failpoint;
use crate::index::PIPELINE_VERSION;
use crate::migrate::{self, MigrationReport};
use crate::{presets, shoot};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Hash = String;
pub type FolderId = i64;

impl From<rusqlite::Error> for EditError {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
        match &e {
            rusqlite::Error::SqliteFailure(f, _)
                if matches!(f.code, DatabaseBusy | DatabaseLocked) =>
            {
                EditError::LibraryBusy
            }
            _ => EditError::LibraryIo {
                cause: e.to_string(),
            },
        }
    }
}

pub(crate) fn io_err(e: impl std::fmt::Display) -> EditError {
    EditError::LibraryIo {
        cause: e.to_string(),
    }
}

fn folder_exists(c: &Connection, id: FolderId) -> Result<bool, EditError> {
    Ok(
        c.query_row("SELECT 1 FROM folders WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some(),
    )
}

fn arg(name: &str, why: &str) -> EditError {
    EditError::Arg {
        name: name.to_string(),
        why: why.to_string(),
    }
}

// ---------- types ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Raw,
    Jpeg,
    Png,
    Tiff,
}

impl FileKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Tiff => "tiff",
        }
    }

    fn from_db(s: &str) -> Option<Self> {
        match s {
            "raw" => Some(Self::Raw),
            "jpeg" => Some(Self::Jpeg),
            "png" => Some(Self::Png),
            "tiff" => Some(Self::Tiff),
            _ => None,
        }
    }
}

/// S04 item 1; the RAW order is the pairing order of item 19.
const RAW_EXT: [&str; 11] = [
    "arw", "cr2", "cr3", "nef", "nrw", "raf", "rw2", "orf", "dng", "pef", "srw",
];

pub(crate) fn kind_of(p: &Path) -> Option<FileKind> {
    let e = p.extension()?.to_str()?.to_ascii_lowercase();
    match e.as_str() {
        "jpg" | "jpeg" => Some(FileKind::Jpeg),
        "png" => Some(FileKind::Png),
        "tif" | "tiff" => Some(FileKind::Tiff),
        _ if RAW_EXT.contains(&e.as_str()) => Some(FileKind::Raw),
        _ => None,
    }
}

fn raw_rank(p: &Path) -> usize {
    let e = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    RAW_EXT.iter().position(|x| *x == e).unwrap_or(usize::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    None,
    Pick,
    Reject,
}

impl Flag {
    pub(crate) fn as_db(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Pick => "pick",
            Self::Reject => "reject",
        }
    }

    fn from_db(s: &str) -> Self {
        match s {
            "pick" => Self::Pick,
            "reject" => Self::Reject,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExportState {
    Left,
    Changed,
    Exported,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ItemKey {
    Hash(String),
    Pending(PathBuf),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    CaptureTime,
    Name,
    Rating,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Filter {
    pub min_rating: u8,
    pub flags: Option<Vec<Flag>>,
    pub edited: Option<bool>,
    pub export: Option<Vec<ExportState>>,
    pub kinds: Option<Vec<FileKind>>,
    pub offline: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Query {
    pub folder: Option<FolderId>,
    pub sort: Sort,
    pub descending: bool,
    pub show_paired_jpegs: bool,
    pub filter: Filter,
}

/// A smart list of Library's sidebar (S10 §2.7.2). Its terms win over a chip's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Smart {
    Unedited,
    Unexported,
}

/// How Library shows the photos: the filter chips (S04 item 23), a smart list and the sort.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GridOptions {
    pub sort: Sort,
    pub descending: bool,
    pub kept: bool,
    pub rejected: bool,
    pub edited: bool,
    pub exported: bool,
    pub min_rating: u8,
    pub smart: Option<Smart>,
}

impl GridOptions {
    /// The query for this view of `folder` (all folders when None). Terms combine with AND, values inside one
    /// term with OR (S04 item 23); paired JPEGs stay hidden.
    pub fn query(&self, folder: Option<FolderId>) -> Query {
        let flags: Vec<Flag> = [(self.kept, Flag::Pick), (self.rejected, Flag::Reject)]
            .into_iter()
            .filter_map(|(on, f)| on.then_some(f))
            .collect();
        let exported = self.exported.then(|| vec![ExportState::Exported]);
        let (edited, export) = match self.smart {
            Some(Smart::Unedited) => (Some(false), exported),
            Some(Smart::Unexported) => (
                Some(true),
                Some(vec![ExportState::Left, ExportState::Changed]),
            ),
            None => (self.edited.then_some(true), exported),
        };
        Query {
            folder,
            sort: self.sort,
            descending: self.descending,
            show_paired_jpegs: false,
            filter: Filter {
                min_rating: self.min_rating,
                flags: (!flags.is_empty()).then_some(flags),
                edited,
                export,
                kinds: None,
                offline: None,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Item {
    pub key: ItemKey,
    pub path: Option<PathBuf>,
    pub name: String,
    pub kind: FileKind,
    pub captured_at: Option<String>,
    pub rating: u8,
    pub flag: Flag,
    pub edited: bool,
    pub export_state: ExportState,
    pub offline: bool,
    /// How many versions the photo has (S05 §2.18); absent when it was never versioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub versions: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Folder {
    pub id: FolderId,
    pub path: PathBuf,
    pub offline: bool,
    pub photos: u64,
    pub pending: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScanReport {
    pub listed: u64,
    pub new_pending: u64,
    pub known: u64,
    pub pending: u64,
    pub vanished: u64,
    pub unreadable: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HashReport {
    pub hashed: u64,
    pub failed: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub current: Option<PathBuf>,
}

/// What became of one photo of a running import or export (S15 E9, E10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    /// Import: the photo is copied; the copy is not read back yet.
    Copied,
    /// Import: the copy, and that of its camera JPEG, was read back and has the hash of the card's file.
    Checked,
    /// Import: an earlier import copied and checked it; this one did not read the copy again.
    Already,
    /// Export: the file is written and recorded.
    Written,
    /// Export: the file of an earlier export is still right; nothing was written.
    Unchanged,
    Failed,
}

/// One photo's news in a running import or export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileStep {
    /// Import: the file on the card. Export: the original.
    pub path: PathBuf,
    pub state: FileState,
    /// Export: the photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hash: Option<Hash>,
    /// Export: the slot of a version that is not the open one, as in the plan's item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<u32>,
    /// `Failed` only. Export: the code the report has in `failed`. Import: `name_taken`, other files in the trip have
    /// every name it could get, or the name of its camera JPEG (the photo itself is then in the trip); `copy_failed`, the
    /// copy could not be made or did not match, and is not in the trip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reason: Option<String>,
}

/// Hears a `FileStep` with the `done` and `total` of that moment; a photo's last step comes before the `Progress`
/// call that counts it.
pub type OnFile<'a> = &'a dyn Fn(FileStep, u64, u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ThumbKind {
    Base,
    Edited,
}

/// S01 §3.4 origins. Only the unpinned ones; the pinned ones belong to Phase 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Initial,
    Edit,
    Preset,
    Paste,
    Auto,
    Reset,
    Restore,
    Migrate,
    Sync,
    // Another version of the photo was opened (S05 §2.18). Not a doc comment: that would make the schema a oneOf.
    Version,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Edit => "edit",
            Self::Preset => "preset",
            Self::Paste => "paste",
            Self::Auto => "auto",
            Self::Reset => "reset",
            Self::Restore => "restore",
            Self::Migrate => "migrate",
            Self::Sync => "sync",
            Self::Version => "version",
        }
    }
}

/// The stored document as `state` reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum StateDoc {
    Current(EditDoc),
    Newer {
        v: u64,
        raw: String,
    },
    /// The stored text did not parse or validate.
    Unreadable {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PhotoState {
    pub hash: String,
    pub document: StateDoc,
    pub rating: u8,
    pub flag: Flag,
    pub look_source: String,
    pub reason: Option<String>,
    pub rev_edit: u64,
    pub rev_rating: u64,
    pub rev_flag: u64,
    // the ones that still hold this photo come first
    pub paths: Vec<PathBuf>,
    pub offline: bool,
}

impl PhotoState {
    /// A file on disk that still holds this photo.
    pub fn original(&self) -> Option<&PathBuf> {
        self.paths.first().filter(|_| !self.offline)
    }
}

/// One `history` row (S01 §3.4), as `history` lists it; `label` also holds the reason of an `auto` entry and the photo a
/// `paste` came from. `document` is `Unreadable` for an
/// `unreadable` entry and for text that does not parse; `readable` is false only for the first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryEntry {
    pub seq: u64,
    pub origin: String,
    pub label: Option<String>,
    pub device: String,
    pub created_at: String,
    /// The `edit` revision the document had (set for `sync` and `sync_loser`, S01 §3.4).
    pub rev: Option<u64>,
    pub pinned: bool,
    pub is_cursor: bool,
    pub readable: bool,
    pub document: StateDoc,
}

/// One photo of `commit_batch` (S05 §3.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BatchItem {
    pub hash: Hash,
    pub doc: EditDoc,
    /// As in `Library::commit`.
    pub reason: Option<String>,
    /// The cursor `seq` current when `doc` was computed; `Some(0)` = the photo had no history yet;
    /// `None` = not checked.
    pub expect_cursor: Option<u64>,
}

/// What a batch did (S05 §3.3): every item is in exactly one of the three lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BatchReport {
    /// The photo and the history `seq` the batch wrote (`undo_batch`: the `seq` now at the cursor).
    pub changed: Vec<(Hash, u64)>,
    pub unchanged: Vec<Hash>,
    /// A stable code per skipped photo.
    pub skipped: Vec<(ItemKey, String)>,
    /// The cancel flag stopped the batch before its commit; nothing was written.
    pub cancelled: bool,
}

/// What a batch writes for one photo, from the document the transaction read.
pub(crate) struct Planned {
    pub doc: EditDoc,
    pub reason: Option<String>,
    pub expect_cursor: Option<u64>,
}

enum Outcome {
    Changed(u64),
    Unchanged,
    Skipped(&'static str),
}

/// S05 §2.10: items per batch.
const MAX_BATCH: usize = 5000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Counts {
    pub total: u64,
    pub exported: u64,
    pub left: u64,
    pub changed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExportRowState {
    Writing,
    Done,
}

/// S08 §3.2. In `mark_exported` rows (and rows made before S08) the numbers read back as 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportMeta {
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub quality: u8,
    pub bytes: u64,
    pub metadata: MetadataMode,
    pub enlarge: Option<String>,
    pub format_v: u32,
    pub file_hash: String,
    pub state: ExportRowState,
    pub tmp: Option<String>,
    /// The version whose file this is, when it was not the open one (S08 §2 item 21): never counts as the photo's own export.
    #[serde(default)]
    pub slot: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportRow {
    pub hash: String,
    pub path: PathBuf,
    pub edit_hash: Option<String>,
    pub exported_at: String,
    pub meta: ExportMeta,
}

/// A rational as read from EXIF: numerator and denominator.
pub type Ratio = (u32, u32);

/// The GPS IFD entries of an original (S04 §3 `Meta.gps`), as read; written back by S08 §2 item 4.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Gps {
    pub version: Option<[u8; 4]>,
    pub lat_ref: Option<String>,
    pub lat: Option<[Ratio; 3]>,
    pub lon_ref: Option<String>,
    pub lon: Option<[Ratio; 3]>,
    pub alt_ref: Option<u8>,
    pub alt: Option<Ratio>,
    pub timestamp: Option<[Ratio; 3]>,
    pub date_stamp: Option<String>,
}

/// S04 §3 `Meta`: the fields of `photo_meta`, plus the ones S08 §2 item 4 writes. `exif::read` fills it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Meta {
    pub captured_at: Option<String>,
    pub width: u32,
    pub height: u32,
    pub orientation: u16,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub shutter_s: Option<f64>,
    pub aperture: Option<f64>,
    pub focal_mm: Option<f64>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub offset_time_original: Option<String>,
    pub artist: Option<String>,
    pub copyright: Option<String>,
    pub exposure_time: Option<Ratio>,
    pub fnumber: Option<Ratio>,
    pub focal_length: Option<Ratio>,
    pub gps: Option<Gps>,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            captured_at: None,
            width: 0,
            height: 0,
            orientation: 1,
            camera: None,
            lens: None,
            iso: None,
            shutter_s: None,
            aperture: None,
            focal_mm: None,
            make: None,
            model: None,
            offset_time_original: None,
            artist: None,
            copyright: None,
            exposure_time: None,
            fnumber: None,
            focal_length: None,
            gps: None,
        }
    }
}

// ---------- time ----------

/// `YYYY-MM-DDTHH:MM:SS` (UTC) of Unix seconds.
pub(crate) fn iso_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Local time `secs` from now in SQLite's `strftime` format.
pub(crate) fn now_local(format: &str, secs: u32) -> Result<String, EditError> {
    // ponytail: SQLite knows the time zone; std does not, and a date crate would be a dependency.
    Ok(Connection::open_in_memory()?.query_row(
        "SELECT strftime(?1, 'now', 'localtime', ?2)",
        [format, &format!("+{secs} seconds")],
        |r| r.get(0),
    )?)
}

pub(crate) fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    iso_utc(secs)
}

fn civil_days(y: i64, m: i64, d: i64) -> Option<i64> {
    if y < 1 {
        return None;
    }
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
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Parses ISO 8601 (`YYYY-MM-DDTHH:MM[:SS][.sub][Z|±HH[:MM]]`) and EXIF (`YYYY:MM:DD HH:MM:SS`)
/// capture-time strings into `(unix_secs, subsec_nanos)`.
fn parse_timestamp(s: &str) -> Option<(i64, u32)> {
    let s = s.trim();
    if s.len() < 10 {
        return None;
    }
    let b = s.as_bytes();
    let sep = *b.get(4)?;
    if !matches!(sep, b'-' | b':' | b'/') || b.get(7) != Some(&sep) {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    let days = civil_days(y, m, d)?;
    let rest = s.get(10..)?.trim_start_matches(['T', 't', ' ']);
    if rest.is_empty() {
        return matches!(sep, b'-' | b'/').then(|| (days.saturating_mul(86_400), 0));
    }
    if rest.len() < 5 || rest.as_bytes().get(2) != Some(&b':') {
        return None;
    }
    let hh: i64 = rest.get(0..2)?.parse().ok()?;
    let mm: i64 = rest.get(3..5)?.parse().ok()?;
    if !(0..=23).contains(&hh) || !(0..=59).contains(&mm) {
        return None;
    }
    let mut tail = rest.get(5..)?;
    let ss: i64 = if tail.starts_with(':') {
        let v: i64 = tail.get(1..3)?.parse().ok()?;
        if !(0..=60).contains(&v) {
            return None;
        }
        tail = tail.get(3..)?;
        v
    } else {
        0
    };
    let mut nanos: u32 = 0;
    if tail.starts_with(['.', ',']) {
        let after = tail.get(1..)?;
        let digits_len = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits_len == 0 {
            return None;
        }
        let digits = after.get(..digits_len)?;
        let mut acc: u32 = 0;
        for i in 0..9 {
            let digit = digits
                .as_bytes()
                .get(i)
                .map_or(0, |c| u32::from(c.saturating_sub(b'0')));
            acc = acc * 10 + digit;
        }
        nanos = acc;
        tail = after.get(digits_len..)?;
    }
    let tail = tail.trim();
    let offset_secs: i64 = if tail.is_empty() || tail == "Z" || tail == "z" {
        0
    } else if tail.starts_with(['+', '-']) {
        let sign: i64 = if tail.starts_with('-') { -1 } else { 1 };
        let tz = tail.get(1..)?;
        let (oh, om): (i64, i64) = match tz.len() {
            2 => (tz.parse().ok()?, 0),
            4 => (tz.get(0..2)?.parse().ok()?, tz.get(2..4)?.parse().ok()?),
            5 if tz.as_bytes().get(2) == Some(&b':') => {
                (tz.get(0..2)?.parse().ok()?, tz.get(3..5)?.parse().ok()?)
            }
            _ => return None,
        };
        if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };
    let secs = days
        .saturating_mul(86_400)
        .saturating_add(hh * 3600 + mm * 60 + ss.min(59))
        .saturating_sub(offset_secs);
    Some((secs, nanos))
}

fn mtime_key(mtime_ns: Option<i64>) -> (i64, u32) {
    match mtime_ns {
        Some(ns) => (
            ns.div_euclid(1_000_000_000),
            ns.rem_euclid(1_000_000_000) as u32,
        ),
        None => (i64::MIN, 0),
    }
}

fn capture_sort_key(captured_at: Option<&str>, mtime_ns: Option<i64>) -> (i64, u32) {
    captured_at
        .and_then(parse_timestamp)
        .unwrap_or_else(|| mtime_key(mtime_ns))
}

pub(crate) fn mtime_ns(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64)
}

/// The file at `path` is still the one its `paths` row was read from: same size and mtime. Another card at the same
/// path has the same file names, so being there is not enough. A row a rawflow 1 index left without them passes.
fn is_original(path: &Path, size: Option<i64>, mtime: Option<i64>) -> bool {
    std::fs::metadata(path).is_ok_and(|m| {
        size.is_none_or(|s| s == m.len() as i64) && mtime.is_none_or(|t| t == mtime_ns(&m))
    })
}

// ---------- schema ----------

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS photos(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, added_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS paths(
  path TEXT PRIMARY KEY, hash TEXT NOT NULL REFERENCES photos(hash), present INTEGER NOT NULL DEFAULT 1,
  seen_at TEXT, size INTEGER, mtime_ns INTEGER, folder_id INTEGER REFERENCES folders(id));
CREATE INDEX IF NOT EXISTS paths_hash ON paths(hash);
CREATE TABLE IF NOT EXISTS state(
  hash TEXT PRIMARY KEY REFERENCES photos(hash), doc_json TEXT, cursor INTEGER, next_seq INTEGER NOT NULL DEFAULT 1,
  rating INTEGER NOT NULL DEFAULT 0, flag TEXT NOT NULL DEFAULT '', look_source TEXT NOT NULL DEFAULT 'default', reason TEXT,
  rev_edit INTEGER NOT NULL DEFAULT 0, rev_rating INTEGER NOT NULL DEFAULT 0, rev_flag INTEGER NOT NULL DEFAULT 0,
  dev_edit TEXT NOT NULL DEFAULT '', dev_rating TEXT NOT NULL DEFAULT '', dev_flag TEXT NOT NULL DEFAULT '',
  vv_edit TEXT NOT NULL DEFAULT '{}', vv_rating TEXT NOT NULL DEFAULT '{}', vv_flag TEXT NOT NULL DEFAULT '{}');
CREATE TABLE IF NOT EXISTS history(
  hash TEXT NOT NULL, seq INTEGER NOT NULL, doc_json TEXT NOT NULL, origin TEXT NOT NULL, label TEXT, device TEXT NOT NULL,
  rev INTEGER, doc_hash TEXT, pinned INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, PRIMARY KEY(hash, seq));
CREATE UNIQUE INDEX IF NOT EXISTS history_loser ON history(hash, rev, device, doc_hash) WHERE doc_hash IS NOT NULL;
CREATE TABLE IF NOT EXISTS exports(
  hash TEXT NOT NULL, path TEXT NOT NULL, edit_hash TEXT, exported_at TEXT NOT NULL,
  format TEXT, width INTEGER, height INTEGER, quality INTEGER, bytes INTEGER, metadata TEXT, enlarge TEXT,
  format_v INTEGER, file_hash TEXT, state TEXT NOT NULL DEFAULT 'done', tmp TEXT, PRIMARY KEY(hash, path));
CREATE TABLE IF NOT EXISTS migrations(
  source TEXT NOT NULL, row_id TEXT NOT NULL, hash TEXT, status TEXT NOT NULL, why TEXT, PRIMARY KEY(source, row_id));
CREATE TABLE IF NOT EXISTS migration_sources(
  source TEXT PRIMARY KEY, size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, wal_size INTEGER NOT NULL DEFAULT 0,
  wal_mtime_ns INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, added_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pending_files(
  path TEXT PRIMARY KEY, folder_id INTEGER NOT NULL REFERENCES folders(id), size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL,
  kind TEXT NOT NULL, fail_count INTEGER NOT NULL DEFAULT 0, found_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pairs(
  jpeg_path TEXT PRIMARY KEY, raw_path TEXT NOT NULL, folder_id INTEGER NOT NULL REFERENCES folders(id));
CREATE TABLE IF NOT EXISTS photo_meta(
  hash TEXT PRIMARY KEY REFERENCES photos(hash), kind TEXT NOT NULL, captured_at TEXT, width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0, orientation INTEGER NOT NULL DEFAULT 1, camera TEXT, lens TEXT, iso INTEGER,
  shutter_s REAL, aperture REAL, focal_mm REAL);
CREATE TABLE IF NOT EXISTS photo_checks(hash TEXT PRIMARY KEY, v INTEGER NOT NULL, suggestion TEXT NOT NULL, measured_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS photo_info(
  hash TEXT PRIMARY KEY REFERENCES photos(hash), title TEXT NOT NULL, caption TEXT NOT NULL, keywords TEXT NOT NULL,
  creator TEXT NOT NULL, copyright TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS versions(
  hash TEXT NOT NULL REFERENCES photos(hash), slot INTEGER NOT NULL, name TEXT NOT NULL, doc_json TEXT,
  open INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(hash, slot));
CREATE TABLE IF NOT EXISTS backup_runs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, trip TEXT NOT NULL, folder TEXT, dest TEXT, exports_dest TEXT,
  parts TEXT NOT NULL, files TEXT NOT NULL, raws INTEGER NOT NULL, videos INTEGER NOT NULL, edits INTEGER NOT NULL,
  exports INTEGER NOT NULL, bytes INTEGER NOT NULL, failed INTEGER NOT NULL, damaged INTEGER NOT NULL DEFAULT 0,
  verified_at TEXT, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS preset_revs(
  id TEXT PRIMARY KEY, rev INTEGER NOT NULL DEFAULT 0, device TEXT NOT NULL DEFAULT '', vv TEXT NOT NULL DEFAULT '{}');
CREATE TABLE IF NOT EXISTS tombstones(
  kind TEXT NOT NULL, key TEXT NOT NULL, deleted INTEGER NOT NULL, rev INTEGER NOT NULL, device TEXT NOT NULL,
  device_name TEXT NOT NULL, PRIMARY KEY(kind, key));
";

/// Columns added to tables that existed before them. An older rawflow still opens the library, but its undo does not
/// move `versions.open` (S01 §3.4: accepted, nothing has shipped).
fn add_columns(c: &mut Connection) -> Result<(), EditError> {
    let tx = write_tx(c)?;
    for (table, column, kind) in [
        // the version that was open when the entry was written; NULL = never versioned then
        ("history", "slot", "INTEGER"),
        // the name a person gave the step; NULL = none
        ("history", "name", "TEXT"),
        // the version that was rendered; NULL = the photo's own file
        ("exports", "slot", "INTEGER"),
    ] {
        let has: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |r| r.get(0),
        )?;
        if !has {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
        }
    }
    tx.commit()?;
    Ok(())
}

// ---------- file metadata ----------

/// S04 item 30: `exif::read` when a file is hashed; a file it cannot read gives the defaults
/// (0 × 0, orientation 1, the rest NULL).
fn read_meta(path: &Path) -> Meta {
    crate::exif::read(path).unwrap_or_default()
}

// ---------- documents and hashes ----------

pub(crate) fn load_doc(raw: &Option<String>) -> StateDoc {
    match raw {
        None => StateDoc::Current(implicit()),
        Some(s) => match EditDoc::parse(s) {
            Ok(Loaded::Current(d)) => StateDoc::Current(d),
            Ok(Loaded::Newer { v, raw }) => StateDoc::Newer { v, raw },
            Err(_) => StateDoc::Unreadable { text: s.clone() },
        },
    }
}

/// S01 §3.4: canonical document, 0, preset fingerprint, 0, pipeline version. `None` while the
/// named preset is not installed.
pub(crate) fn hash_doc(doc: &EditDoc, fps: &HashMap<String, String>) -> Option<String> {
    let fp = match &doc.preset {
        None => "",
        Some(r) => fps.get(r.split('@').next().unwrap_or(r))?.as_str(),
    };
    let mut h = blake3::Hasher::new();
    h.update(doc.to_canonical_json().as_bytes());
    h.update(&[0]);
    h.update(fp.as_bytes());
    h.update(&[0]);
    h.update(&PIPELINE_VERSION.to_le_bytes());
    Some(h.finalize().to_hex().to_string())
}

fn hash_stored(
    raw: &Option<String>,
    fps: &HashMap<String, String>,
) -> Result<Option<String>, EditError> {
    match load_doc(raw) {
        StateDoc::Current(d) => Ok(hash_doc(&d, fps)),
        StateDoc::Newer { v, .. } => Err(EditError::DocNewer { v }),
        StateDoc::Unreadable { .. } => Err(EditError::DocParse),
    }
}

fn is_edited(raw: &Option<String>) -> bool {
    match load_doc(raw) {
        StateDoc::Current(d) => d.to_canonical_json() != implicit().to_canonical_json(),
        _ => true,
    }
}

/// S04 item 23 / S01 `export_counts`. `rows` = (`edit_hash`, done) of the photo's `exports` rows.
fn export_state_of(
    rows: &[(Option<String>, bool)],
    current: Result<Option<String>, EditError>,
) -> ExportState {
    let done: Vec<&Option<String>> = rows.iter().filter(|r| r.1).map(|r| &r.0).collect();
    if done.is_empty() {
        return ExportState::Left;
    }
    match current {
        Ok(Some(h)) if done.iter().any(|d| d.as_deref() == Some(h.as_str())) => {
            ExportState::Exported
        }
        _ => ExportState::Changed,
    }
}

// ---------- the library ----------

mod checks;
mod clipboard;
mod copies;
mod hand;
mod info;
mod panel;
mod runs;
mod settings;
mod steps;
mod versions;
pub use clipboard::*;
pub use copies::{copies, copy_plan, restore_copy, CopyKind, CopyPlan, CopyRestored, LibraryCopy};
pub use info::PhotoInfo;
pub use panel::*;
pub use runs::{EditBackup, EditVersion};
pub(crate) use runs::{ExportedFile, PhotoNow, Put};
pub(crate) use settings::is_bidi;
pub use settings::{ImportPageStyle, PanelLayout, Setting, Theme};
pub use steps::{FoldedStep, HistoryRow, NamedStep};
pub use versions::{PhotoVersion, PhotoVersions};

pub struct Library {
    conn: Mutex<Connection>,
    device: String,
    /// `<data_dir>/library`: holds `library.db` and `tmp/`; its parent holds the v1 indexes.
    dir: PathBuf,
    cache_dir: PathBuf,
    /// Bytes in `<cache_dir>/thumbs`: seeded by a scan at open, plus each write (S04 item 27).
    thumb_bytes: AtomicU64,
    /// `library.lock`, held shared; after `conn`, so that it is freed when the connection is closed.
    _lock: Option<std::fs::File>,
}

/// The schema migrations, script i from version i+1 to i+2: none yet, nothing has shipped (S04 item 28).
const SCRIPTS: &[&str] = &[];
/// The newest `schema_version` this rawflow reads.
const NEWEST: usize = 1 + SCRIPTS.len();

/// `meta.schema_version`, read without writing; `None` in a file that has none. Above `newest` is `E_LIBRARY_NEWER`.
fn read_version(conn: &Connection, newest: usize) -> Result<Option<usize>, EditError> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')",
        [],
        |r| r.get(0),
    )?;
    if !has_meta {
        return Ok(None);
    }
    let version: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match version.map(|v| v.parse::<u32>()) {
        None => Ok(None),
        Some(Ok(0)) => Err(io_err("meta.schema_version is below 1")),
        Some(Ok(v)) if v as usize > newest => Err(EditError::LibraryNewer { version: v }),
        Some(Ok(v)) => Ok(Some(v as usize)),
        Some(Err(_)) => Err(io_err("meta.schema_version is not a number")),
    }
}

pub(crate) struct StateRow {
    pub(crate) doc_json: Option<String>,
    pub(crate) cursor: Option<i64>,
    pub(crate) next_seq: i64,
    rating: u8,
    pub(crate) flag: Flag,
    look_source: String,
    reason: Option<String>,
    pub(crate) rev_edit: i64,
    rev_rating: i64,
    rev_flag: i64,
}

pub(crate) fn state_row(c: &Connection, hash: &str) -> Result<StateRow, EditError> {
    c.query_row(
        "SELECT doc_json, next_seq, rating, flag, look_source, reason, rev_edit, rev_rating, rev_flag, cursor
         FROM state WHERE hash = ?1",
        [hash],
        |r| {
            Ok(StateRow {
                doc_json: r.get(0)?,
                cursor: r.get(9)?,
                next_seq: r.get(1)?,
                rating: r.get::<_, i64>(2)?.clamp(0, 5) as u8,
                flag: Flag::from_db(&r.get::<_, String>(3)?),
                look_source: r.get(4)?,
                reason: r.get(5)?,
                rev_edit: r.get(6)?,
                rev_rating: r.get(7)?,
                rev_flag: r.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| EditError::PhotoUnknown {
        hash: hash.to_string(),
    })
}

/// A write transaction that takes the lock at once, so the 5 s busy timeout applies (a read
/// transaction upgraded to a write one gets `E_LIBRARY_BUSY` without waiting).
pub(crate) fn write_tx(c: &mut Connection) -> Result<Transaction<'_>, EditError> {
    Ok(c.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

/// S01 §2.10: unpinned entries kept per photo.
const MAX_UNPINNED: i64 = 200;

fn implicit_text() -> String {
    implicit().to_canonical_json()
}

/// The stored document, or the error that refuses an edit of it (`E_DOC_NEWER`, `E_DOC_PARSE`).
fn readable(st: &StateRow) -> Result<EditDoc, EditError> {
    match load_doc(&st.doc_json) {
        StateDoc::Current(d) => Ok(d),
        StateDoc::Newer { v, .. } => Err(EditError::DocNewer { v }),
        StateDoc::Unreadable { .. } => Err(EditError::DocParse),
    }
}

/// One new current document: what `commit`, `reset` and `restore` write (S01 §2.10).
struct Append<'a> {
    canon: &'a str,
    origin: Origin,
    reason: Option<&'a str>,
    /// The photo's document from before its first entry, kept as `initial`.
    prior: Option<String>,
}

fn append_edit(
    tx: &Transaction,
    hash: &str,
    st: &StateRow,
    device: &str,
    a: &Append,
) -> Result<i64, EditError> {
    let t = now();
    let insert = |seq: i64, text: &str, origin: Origin, label: Option<&str>| {
        tx.execute(
            "INSERT INTO history(hash, seq, doc_json, origin, label, device, rev, doc_hash, pinned, created_at, slot)
             VALUES(?1, ?2, ?3, ?4, ?7, ?5, NULL, NULL, 0, ?6, (SELECT slot FROM versions WHERE hash = ?1 AND open))",
            params![hash, seq, text, origin.as_str(), device, t, label],
        )
    };
    let mut seq = st.next_seq;
    if let Some(prior) = &a.prior {
        insert(seq, prior, Origin::Initial, None)?;
        seq += 1;
    }
    // the unpinned entries above the cursor (a redo tail) go first; steps of other versions stay, and then the open
    // version is opened again after them, so undoing this edit gives the document it was made on
    if let Some(c) = st.cursor {
        if versions::drop_undone(tx, hash, c)? {
            let now_doc = st.doc_json.clone().unwrap_or_else(implicit_text);
            insert(seq, &now_doc, Origin::Version, None)?;
            versions::label_opened(tx, hash, seq)?;
            seq += 1;
        }
    }
    // why it was made, or where it came from; `state.reason` holds only the current look's
    let label = a
        .reason
        .filter(|_| matches!(a.origin, Origin::Auto | Origin::Paste));
    insert(seq, a.canon, a.origin, label)?;
    let unpinned: i64 = tx.query_row(
        "SELECT COUNT(*) FROM history WHERE hash = ?1 AND pinned = 0",
        [hash],
        |r| r.get(0),
    )?;
    if unpinned > MAX_UNPINNED {
        let oldest_kept: i64 = tx.query_row(
            "SELECT seq FROM history WHERE hash = ?1 AND pinned = 0 ORDER BY seq LIMIT 1 OFFSET ?2",
            params![hash, unpinned - MAX_UNPINNED],
            |r| r.get(0),
        )?;
        steps::drop_steps(tx, hash, "seq < ?2", oldest_kept)?;
    }
    let (look_source, reason) = match a.origin {
        // Auto without a reason corrected values and chose no look (S15 §3.4): the look's source and reason stay.
        Origin::Auto if a.reason.is_some() => ("auto".to_string(), a.reason.map(str::to_string)),
        Origin::Preset => ("manual".to_string(), a.reason.map(str::to_string)),
        Origin::Reset => ("default".to_string(), None),
        _ => (st.look_source.clone(), st.reason.clone()),
    };
    tx.execute(
        "UPDATE state SET doc_json = ?2, cursor = ?3, next_seq = ?4, rev_edit = ?5, dev_edit = ?6,
           vv_edit = json_set(vv_edit, '$.\"' || ?6 || '\"', ?5), look_source = ?7, reason = ?8 WHERE hash = ?1",
        params![
            hash,
            a.canon,
            seq,
            seq + 1,
            st.rev_edit + 1,
            device,
            look_source,
            reason
        ],
    )?;
    Ok(seq)
}

/// Undo and redo: the cursor moves, nothing is appended. The version the entry was made in becomes the open one
/// (S05 §2.18).
fn move_cursor(
    tx: &Transaction,
    hash: &str,
    st: &StateRow,
    device: &str,
    seq: i64,
    text: &str,
) -> Result<(), EditError> {
    tx.execute(
        "UPDATE state SET doc_json = ?2, cursor = ?3, rev_edit = ?4, dev_edit = ?5,
           vv_edit = json_set(vv_edit, '$.\"' || ?5 || '\"', ?4) WHERE hash = ?1",
        params![hash, text, seq, st.rev_edit + 1, device],
    )?;
    let slot: Option<u32> = tx
        .query_row(
            "SELECT v.slot FROM history h JOIN versions v ON v.hash = h.hash AND v.slot = h.slot
             WHERE h.hash = ?1 AND h.seq = ?2 AND NOT v.open",
            params![hash, seq],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(slot) = slot {
        let newest = versions::newest_open(tx, hash)?;
        versions::set_open(tx, hash, slot, &newest.or_else(|| st.doc_json.clone()))?;
    }
    Ok(())
}

/// What `commit` does to one photo inside a transaction (S01 §2.10), shared with `commit_batch`.
/// `Some(seq)` = the entry written; `None` = `doc` equals `current`, no entry and no revision (with
/// `origin` `Auto` or `Preset` the look source and reason are still stored).
#[allow(clippy::too_many_arguments)] // ponytail: two callers; a struct would only rename the list
fn write_doc(
    tx: &Transaction,
    device: &str,
    hash: &str,
    st: &StateRow,
    current: &EditDoc,
    doc: &EditDoc,
    origin: Origin,
    reason: Option<&str>,
) -> Result<Option<u64>, EditError> {
    let canon = doc.to_canonical_json();
    if current.to_canonical_json() == canon {
        let (source, why) = match origin {
            Origin::Auto if reason.is_some() => ("auto", reason.map(str::to_string)),
            Origin::Preset => ("manual", reason.map(str::to_string)),
            _ => return Ok(None),
        };
        if st.look_source != source || st.reason != why {
            tx.execute(
                "UPDATE state SET look_source = ?2, reason = ?3 WHERE hash = ?1",
                params![hash, source, why],
            )?;
        }
        return Ok(None);
    }
    let prior = st
        .cursor
        .is_none()
        .then(|| st.doc_json.clone().unwrap_or_else(implicit_text));
    let a = Append {
        canon: &canon,
        origin,
        reason,
        prior,
    };
    let seq = append_edit(tx, hash, st, device, &a)?;
    Ok(Some(seq.max(0) as u64))
}

fn write_rating(tx: &Transaction, device: &str, hash: &str, rating: u8) -> Result<(), EditError> {
    let st = state_row(tx, hash)?;
    if st.rating != rating {
        tx.execute(
            "UPDATE state SET rating = ?2, rev_rating = ?3, dev_rating = ?4,
               vv_rating = json_set(vv_rating, '$.\"' || ?4 || '\"', ?3) WHERE hash = ?1",
            params![hash, rating, st.rev_rating + 1, device],
        )?;
    }
    Ok(())
}

fn write_flag(tx: &Transaction, device: &str, hash: &str, flag: Flag) -> Result<(), EditError> {
    let st = state_row(tx, hash)?;
    if st.flag != flag {
        tx.execute(
            "UPDATE state SET flag = ?2, rev_flag = ?3, dev_flag = ?4,
               vv_flag = json_set(vv_flag, '$.\"' || ?4 || '\"', ?3) WHERE hash = ?1",
            params![hash, flag.as_db(), st.rev_flag + 1, device],
        )?;
    }
    Ok(())
}

/// S05 §2.10: 1 to 5,000 photos, each once; otherwise `E_ARG` and nothing is written.
fn check_batch<'a>(hashes: impl Iterator<Item = &'a str>, n: usize) -> Result<(), EditError> {
    if !(1..=MAX_BATCH).contains(&n) {
        return Err(arg("items", "give 1 to 5000 photos"));
    }
    let mut seen = HashSet::new();
    for h in hashes {
        if !seen.insert(h) {
            return Err(arg("items", "a photo is given twice"));
        }
    }
    Ok(())
}

/// One photo of `commit_batch`: an unknown, newer or unreadable photo or a changed cursor is
/// skipped, never an error of the batch.
fn batch_one(
    tx: &Transaction,
    device: &str,
    hash: &str,
    origin: Origin,
    plan: impl FnOnce(&EditDoc) -> Planned,
) -> Result<Outcome, EditError> {
    let st = match state_row(tx, hash) {
        Ok(st) => st,
        Err(EditError::PhotoUnknown { .. }) => return Ok(Outcome::Skipped("E_PHOTO_UNKNOWN")),
        Err(e) => return Err(e),
    };
    let current = match readable(&st) {
        Ok(d) => d,
        Err(e) => return Ok(Outcome::Skipped(e.code())),
    };
    let p = plan(&current);
    p.doc.validate()?;
    if let Some(want) = p.expect_cursor {
        if st.cursor.map_or(0, |c| c.max(0) as u64) != want {
            return Ok(Outcome::Skipped("E_BATCH_STALE"));
        }
    }
    let wrote = write_doc(
        tx,
        device,
        hash,
        &st,
        &current,
        &p.doc,
        origin,
        p.reason.as_deref(),
    )?;
    Ok(wrote.map_or(Outcome::Unchanged, Outcome::Changed))
}

/// One photo of `undo_batch`: undone only while its cursor is still `seq`, the entry the batch wrote.
fn undo_one(tx: &Transaction, device: &str, hash: &str, seq: u64) -> Result<Outcome, EditError> {
    let st = match state_row(tx, hash) {
        Ok(st) => st,
        Err(EditError::PhotoUnknown { .. }) => return Ok(Outcome::Skipped("E_PHOTO_UNKNOWN")),
        Err(e) => return Err(e),
    };
    if let Err(e) = readable(&st) {
        return Ok(Outcome::Skipped(e.code()));
    }
    let Some(cursor) = st.cursor.filter(|&c| i64::try_from(seq) == Ok(c)) else {
        return Ok(Outcome::Skipped("E_BATCH_STALE"));
    };
    let to: Option<(i64, String)> = tx
        .query_row(
            "SELECT seq, doc_json FROM history WHERE hash = ?1 AND pinned = 0 AND seq < ?2 ORDER BY seq DESC LIMIT 1",
            params![hash, cursor],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((prev, text)) = to else {
        return Ok(Outcome::Skipped("E_BATCH_STALE"));
    };
    move_cursor(tx, hash, &st, device, prev, &text)?;
    Ok(Outcome::Changed(prev.max(0) as u64))
}

/// A pinned entry (`snapshot`, `unreadable`, `migrate_other`): takes the next `seq`, moves no cursor.
pub(crate) fn insert_pinned(
    tx: &Transaction,
    hash: &str,
    text: &str,
    origin: &str,
    label: Option<&str>,
    device: &str,
) -> Result<(), EditError> {
    let seq: i64 = tx.query_row("SELECT next_seq FROM state WHERE hash = ?1", [hash], |r| {
        r.get(0)
    })?;
    tx.execute(
        "INSERT INTO history(hash, seq, doc_json, origin, label, device, rev, doc_hash, pinned, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, 1, ?7)",
        params![hash, seq, text, origin, label, device, now()],
    )?;
    tx.execute(
        "UPDATE state SET next_seq = ?2 WHERE hash = ?1",
        params![hash, seq + 1],
    )?;
    Ok(())
}

fn new_device_id() -> String {
    // ponytail: blake3 of time, pid and a counter; not a CSPRNG, ids only need to differ between devices.
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut h = blake3::Hasher::new();
    h.update(&nanos.to_le_bytes());
    h.update(&std::process::id().to_le_bytes());
    h.update(&N.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    h.finalize()
        .to_hex()
        .as_str()
        .get(..32)
        .unwrap_or_default()
        .to_string()
}

/// `a/b` and `a/b/` are equal, `a/bc` is not inside `a/b`.
fn inside(path: &Path, parent: &Path) -> bool {
    path.starts_with(parent)
}

/// S04 item 15: `Pending(path)` becomes `Hash(hash)` in a selection; a key that is then there twice
/// stays once, at its first place.
pub fn swap_key(selection: &[ItemKey], path: &Path, hash: &str) -> Vec<ItemKey> {
    let from = ItemKey::Pending(path.to_path_buf());
    let to = ItemKey::Hash(hash.to_string());
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(selection.len());
    for k in selection {
        let k = if *k == from { &to } else { k };
        if seen.insert(k) {
            out.push(k.clone());
        }
    }
    out
}

struct Found {
    path: PathBuf,
    kind: FileKind,
    size: i64,
    mtime: i64,
}

struct Pend {
    path: String,
    folder_id: i64,
    kind: FileKind,
    fail_count: i64,
}

enum Hashed {
    Done(String),
    /// The file changed while hashing, or the pending row or its folder is gone: nothing written.
    Skipped,
    Failed(String),
}

#[derive(Default)]
struct Listing {
    found: Vec<Found>,
    unreadable: u64,
    complete: bool,
    cancelled: bool,
}

fn list_files(root: &Path, cancel: &AtomicBool) -> Result<Listing, EditError> {
    let mut l = Listing {
        complete: true,
        ..Listing::default()
    };
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            l.cancelled = true;
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if dir == root => {
                let path = root.to_string_lossy().into_owned();
                return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
                    EditError::FolderDenied { path }
                } else {
                    EditError::FolderMissing { path }
                });
            }
            Err(_) => {
                l.complete = false;
                continue;
            }
        };
        for ent in rd {
            let Ok(ent) = ent else {
                l.complete = false;
                continue;
            };
            if ent.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(ft) = ent.file_type() else {
                l.unreadable += 1;
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = ent.path();
            if ft.is_dir() {
                // a Sony card's pictures of its videos, which card import leaves out too
                if !path.ends_with("M4ROOT/THMBNL") {
                    stack.push(path);
                }
            } else if ft.is_file() {
                let Some(kind) = kind_of(&path) else { continue };
                match ent.metadata() {
                    Ok(m) => l.found.push(Found {
                        path,
                        kind,
                        size: m.len() as i64,
                        mtime: mtime_ns(&m),
                    }),
                    Err(_) => l.unreadable += 1,
                }
            }
        }
    }
    l.found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(l)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Tok {
    Num(u128),
    Txt(String),
}

/// Natural, case-insensitive order: `img_2` before `IMG_10`.
fn natural_key(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut digits = String::new();
    let mut text = String::new();
    for ch in s.to_lowercase().chars() {
        if ch.is_ascii_digit() {
            if !text.is_empty() {
                out.push(Tok::Txt(std::mem::take(&mut text)));
            }
            digits.push(ch);
        } else {
            if !digits.is_empty() {
                out.push(Tok::Num(
                    std::mem::take(&mut digits).parse().unwrap_or(u128::MAX),
                ));
            }
            text.push(ch);
        }
    }
    if !digits.is_empty() {
        out.push(Tok::Num(digits.parse().unwrap_or(u128::MAX)));
    }
    if !text.is_empty() {
        out.push(Tok::Txt(text));
    }
    out
}

fn orient(mut img: image::DynamicImage, exif: u16) -> image::DynamicImage {
    if let Some(o) = u8::try_from(exif)
        .ok()
        .and_then(image::metadata::Orientation::from_exif)
    {
        img.apply_orientation(o);
    }
    img
}

/// The unedited picture of a file at most `edge` px on its long side, upright: a RAW's embedded
/// thumbnail when it is at least `edge` px, else its embedded preview, else a decode.
/// It is downscaled before it is turned, so the rotation copies a small image, not a full one.
fn decode_base(path: &Path, kind: FileKind, edge: u32) -> Result<image::DynamicImage, String> {
    let small =
        |img: image::DynamicImage| img.resize(edge, edge, image::imageops::FilterType::Triangle);
    std::panic::catch_unwind(|| -> Result<image::DynamicImage, String> {
        if kind == FileKind::Raw {
            use rawler::decoders::RawDecodeParams;
            let src = rawler::rawsource::RawSource::new(path).map_err(|e| e.to_string())?;
            let dec = rawler::get_decoder(&src).map_err(|e| e.to_string())?;
            let p = RawDecodeParams::default();
            let thumb = dec.thumbnail_image(&src, &p).ok().flatten();
            let img = match thumb {
                Some(t) if t.width().max(t.height()) >= edge => Some(t),
                thumb => dec.preview_image(&src, &p).ok().flatten().or(thumb),
            }
            .or_else(|| dec.full_image(&src, &p).ok().flatten());
            // S04 item 25 / PLAN 102: no embedded preview, so the pipeline renders the unedited file.
            // ponytail: a full demosaic then a resize, not a half-size one; render.rs has no half-size decode.
            let Some(img) = img else {
                return render_image(path, &implicit(), "")
                    .map(|rgb| small(image::DynamicImage::ImageRgb8(rgb)));
            };
            let o = dec
                .raw_metadata(&src, &p)
                .ok()
                .and_then(|m| m.exif.orientation)
                .unwrap_or(1);
            Ok(orient(small(img), o))
        } else {
            use image::ImageDecoder;
            let mut dec = image::ImageReader::open(path)
                .map_err(|e| e.to_string())?
                .with_guessed_format()
                .map_err(|e| e.to_string())?
                .into_decoder()
                .map_err(|e| e.to_string())?;
            let o = dec
                .orientation()
                .unwrap_or(image::metadata::Orientation::NoTransforms);
            let mut img = small(image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?);
            img.apply_orientation(o);
            Ok(img)
        }
    })
    .unwrap_or_else(|_| Err("decoder failed".to_string()))
}

/// S04 item 28: from version `at`, each script in one transaction, after a `VACUUM INTO` backup
/// `library.db.bak-v<at>` (never a file copy); the two newest backups stay. A failing script
/// leaves the database as it was before that step and is `E_LIBRARY_IO`. Steps already done stay:
/// each is its own transaction with its own backup, so a failure at step 2 leaves version 2.
fn migrate(
    conn: &mut Connection,
    dir: &Path,
    mut at: usize,
    scripts: &[&str],
) -> Result<(), EditError> {
    for script in scripts.iter().skip(at.saturating_sub(1)) {
        let bak = dir.join(format!("library.db.bak-v{at}"));
        // VACUUM INTO refuses an existing file, e.g. the one a failed step left
        let _ = std::fs::remove_file(&bak);
        conn.execute("VACUUM INTO ?1", [bak.to_string_lossy()])?;
        let mut baks: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
            .map_err(io_err)?
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                let v = n.strip_prefix("library.db.bak-v")?.parse().ok()?;
                Some((v, e.path()))
            })
            .collect();
        baks.sort();
        baks.reverse();
        for (_, old) in baks.iter().skip(2) {
            std::fs::remove_file(old).map_err(io_err)?;
        }
        let tx = write_tx(conn)?;
        tx.execute_batch(script)?;
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            [(at + 1).to_string()],
        )?;
        tx.commit()?;
        at += 1;
    }
    Ok(())
}

/// S04 item 24.
const THUMB_EDGE: u32 = 512;
/// S04 item 27: 2 GiB.
const THUMB_CAP: u64 = 2 << 30;
/// S04 item 27: a thumbnail read touches its mtime at most this often.
const TOUCH_AFTER: Duration = Duration::from_secs(3600);

/// The CPU pipeline's picture of `doc` at 512 px on the long edge (S04 item 25, PLAN 102), as
/// `export` renders: `render::frame`, then `geometry::resize`.
fn render_image(path: &Path, doc: &EditDoc, hash: &str) -> Result<image::RgbImage, String> {
    let (look, _) = crate::edit::to_v1(doc).map_err(|e| e.code().to_string())?;
    let seed = crate::render::grain_seed(hash);
    let (frame, done) = crate::render::guard(|| crate::render::frame(path, &look, doc, seed))
        .map_err(|e| e.code().to_string())?;
    if done
        .skipped_masks
        .iter()
        .any(|m| m.why == crate::local::Skip::NoModel)
    {
        return Err(crate::models::MISSING.into());
    }
    Ok(crate::render::quantize8(&crate::geometry::resize(
        frame, THUMB_EDGE,
    )))
}

/// JPEG quality 80 (S04 item 24), written to a temp file and renamed.
fn write_thumb(img: &image::RgbImage, out: &Path) -> Result<(), String> {
    // a name of its own, so two writers of one thumbnail never share a temp file
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = out.with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    jpeg_encoder::Encoder::new_file(&tmp, 80)
        .and_then(|e| {
            e.encode(
                img.as_raw(),
                img.width() as u16,
                img.height() as u16,
                jpeg_encoder::ColorType::Rgb,
            )
        })
        .map_err(|e| e.to_string())?;
    // another writer may have made the same thumbnail first: then the target is there
    match std::fs::rename(&tmp, out) {
        Ok(()) => Ok(()),
        Err(_) if out.exists() => {
            let _ = std::fs::remove_file(&tmp);
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// After a thumbnail write: add its size to the running total and, only when that is over `cap`,
/// scan the folder, evict and reset the total.
fn account(total: &AtomicU64, dir: &Path, out: &Path, cap: u64) {
    let size = std::fs::metadata(out).map_or(0, |m| m.len());
    if total.fetch_add(size, Ordering::Relaxed) + size > cap {
        total.store(enforce_cap(dir, cap, Some(out)), Ordering::Relaxed);
    }
}

/// Whether `out` is a readable thumbnail. Its mtime is its recency (S04 item 27): touched when
/// it is older than an hour.
fn cached(out: &Path) -> bool {
    if image::open(out).is_err() {
        return false;
    }
    let old = std::fs::metadata(out)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|e| e > TOUCH_AFTER);
    if old {
        let _ = std::fs::File::options()
            .write(true)
            .open(out)
            .and_then(|f| f.set_modified(SystemTime::now()));
    }
    true
}

/// S04 item 27: removes the least recently used files until `dir` holds at most `cap` bytes;
/// `keep` (the file just written) stays; temp files (`*.tmp`, a write in progress) are neither
/// counted nor removed. Returns the bytes left.
pub(crate) fn enforce_cap(dir: &Path, cap: u64, keep: Option<&Path>) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_none_or(|x| x != "tmp"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (m.modified().unwrap_or(UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= cap {
            break;
        }
        if keep != Some(p.as_path()) && std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
    total
}

/// The file name of a `base` thumbnail: BLAKE3 of path, size and mtime (S04 item 25).
fn base_name(path: &Path, size: u64, mtime: i64) -> String {
    let mut h = blake3::Hasher::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(&size.to_le_bytes());
    h.update(&mtime.to_le_bytes());
    format!("{}.jpg", h.finalize().to_hex())
}

/// The `edited` thumbnail of a photo, made when missing. `None` = there is none to make (no edit, a
/// newer or unreadable document, a preset or the model of a mask that is not installed, the original off disk or a failed
/// render): the caller returns `base`.
fn edited_thumb(
    dir: &Path,
    hash: &str,
    doc_json: &Option<String>,
    paths: &[PathBuf],
    cap: u64,
    total: &AtomicU64,
) -> Option<PathBuf> {
    let StateDoc::Current(doc) = load_doc(doc_json) else {
        return None;
    };
    if !is_edited(doc_json) {
        return None;
    }
    let edit_hash = hash_doc(&doc, &presets::fingerprints_cached())?;
    let named = |mark: &str| {
        let name = blake3::hash(format!("{hash}{edit_hash}{mark}").as_bytes()).to_hex();
        dir.join(format!("{name}.jpg"))
    };
    let mut out = named("");
    if cached(&out) {
        return Some(out);
    }
    // A picture that lacks a mask is not made: nothing says what is missing from it.
    let people = crate::subject::available();
    if doc
        .masks()
        .iter()
        .any(|m| crate::local::lacks_model(m, people))
    {
        return None;
    }
    // A picture that lacks its Subject light has a name of its own, so the right one is made once the model is here.
    let unlit = crate::models::lacks_subject(&doc);
    if unlit {
        out = named("unlit");
        if cached(&out) {
            return Some(out);
        }
    }
    let src = paths.iter().find(|p| p.exists())?;
    let img = {
        let _permit = crate::mem::acquire(crate::mem::Class::Background);
        // another caller may have made it while this one waited for the permit
        if cached(&out) {
            return Some(out);
        }
        render_image(src, &doc, hash).ok()?
    };
    if crate::models::lacks_subject(&doc) != unlit {
        return None; // the model came or went meanwhile: the next call makes it
    }
    std::fs::create_dir_all(dir).ok()?;
    write_thumb(&img, &out).ok()?;
    account(total, dir, &out, cap);
    Some(out)
}

impl Library {
    /// `<dir>/library.db`; thumbnails go to `shoot::cache_dir()`.
    pub fn open(dir: &Path) -> Result<Library, EditError> {
        Self::open_in(dir, &shoot::cache_dir())
    }

    pub fn open_default() -> Result<Library, EditError> {
        Self::open(&shoot::data_dir().join("library"))
    }

    pub fn open_in(dir: &Path, cache_dir: &Path) -> Result<Library, EditError> {
        Self::open_scripts(dir, cache_dir, SCRIPTS)
    }

    /// `open_in` with test migration scripts in place of the real, empty list (S04 item 28).
    #[cfg(feature = "failpoints")]
    #[doc(hidden)]
    pub fn open_with_migrations(
        dir: &Path,
        cache_dir: &Path,
        scripts: &[&str],
    ) -> Result<Library, EditError> {
        Self::open_scripts(dir, cache_dir, scripts)
    }

    /// `scripts[i]` migrates version i+1 to i+2; the newest version is `1 + scripts.len()`.
    fn open_scripts(dir: &Path, cache_dir: &Path, scripts: &[&str]) -> Result<Library, EditError> {
        std::fs::create_dir_all(dir).map_err(io_err)?;
        let lock = copies::lock(dir, false)?;
        let mut conn = Connection::open(dir.join("library.db"))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // The version is read before anything is written, so a newer library is left as it was.
        let version = read_version(&conn, 1 + scripts.len())?;
        let known = version.is_some();
        // before any write, so a failed step leaves `library.db` as it was
        if let Some(at) = version {
            migrate(&mut conn, dir, at, scripts)?;
        }
        conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.execute_batch(SCHEMA)?;
        add_columns(&mut conn)?;
        settings::ensure(&conn)?;
        if !known {
            conn.execute(
                "INSERT OR IGNORE INTO meta(key, value) VALUES('schema_version', '1')",
                [],
            )?;
        }
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('device_id', ?1)",
            [new_device_id()],
        )?;
        let device: String =
            conn.query_row("SELECT value FROM meta WHERE key='device_id'", [], |r| {
                r.get(0)
            })?;
        let thumb_bytes = AtomicU64::new(enforce_cap(&cache_dir.join("thumbs"), THUMB_CAP, None));
        let lib = Library {
            conn: Mutex::new(conn),
            device,
            // absolute, so the library dir of a bare name still has a parent (the v1 indexes)
            dir: std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()),
            cache_dir: cache_dir.to_path_buf(),
            thumb_bytes,
            _lock: lock,
        };
        // S06 §2.8, plan entry 119: a delete that was killed after its tombstone is finished. It
        // never stops the library from opening.
        if let Err(e) = crate::preset::finish_deletes(&lib) {
            log::warn!("finishing an interrupted preset delete: {e}");
        }
        Ok(lib)
    }

    pub fn device_id(&self) -> &str {
        &self.device
    }

    /// The folder that holds `library.db` and its `backups`.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub(crate) fn device(&self) -> &str {
        &self.device
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run `f` on the connection. One lock per call: `f` must not call another `Library` method.
    pub(crate) fn with<R>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        f(&mut self.lock())
    }

    // ----- folders -----

    pub fn add_folder(&self, path: &Path) -> Result<FolderId, EditError> {
        let missing = || EditError::FolderMissing {
            path: path.to_string_lossy().into_owned(),
        };
        let canon = std::fs::canonicalize(path).map_err(|_| missing())?;
        if !canon.is_dir() {
            return Err(missing());
        }
        self.with(|c| {
            let tx = write_tx(c)?;
            let rows: Vec<(i64, String)> = tx
                .prepare("SELECT id, path FROM folders")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            let mut children = Vec::new();
            for (id, p) in rows {
                let p = PathBuf::from(p);
                if p == canon {
                    return Ok(id);
                }
                if inside(&canon, &p) {
                    return Err(EditError::FolderNested {
                        path: canon.to_string_lossy().into_owned(),
                        parent: p.to_string_lossy().into_owned(),
                    });
                }
                if inside(&p, &canon) {
                    children.push(id);
                }
            }
            tx.execute(
                "INSERT INTO folders(path, added_at) VALUES(?1, ?2)",
                params![canon.to_string_lossy(), now()],
            )?;
            let id = tx.last_insert_rowid();
            // S04 item 4: a parent of added folders takes over their rows, then their `folders` rows go
            for child in &children {
                for table in ["paths", "pending_files", "pairs"] {
                    tx.execute(
                        &format!("UPDATE {table} SET folder_id = ?1 WHERE folder_id = ?2"),
                        params![id, child],
                    )?;
                }
                failpoint!("merge_folders.mid");
                tx.execute("DELETE FROM folders WHERE id = ?1", [child])?;
            }
            tx.commit()?;
            Ok(id)
        })
    }

    /// S04 item 9: one transaction deletes the folder's `folders`, `pending_files` and `pairs` rows and
    /// sets `paths.folder_id` to NULL on its rows; files, `photos`, `state` and `history` stay.
    pub fn remove_folder(&self, id: FolderId) -> Result<(), EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            let known = tx
                .query_row("SELECT 1 FROM folders WHERE id = ?1", [id], |_| Ok(()))
                .optional()?
                .is_some();
            if !known {
                return Err(arg("folder", "unknown folder id"));
            }
            tx.execute("DELETE FROM pending_files WHERE folder_id = ?1", [id])?;
            failpoint!("remove_folder.mid");
            tx.execute("DELETE FROM pairs WHERE folder_id = ?1", [id])?;
            tx.execute(
                "UPDATE paths SET folder_id = NULL WHERE folder_id = ?1",
                [id],
            )?;
            tx.execute("DELETE FROM folders WHERE id = ?1", [id])?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn folders(&self) -> Result<Vec<Folder>, EditError> {
        let rows: Vec<Folder> = self.with(|c| {
            Ok(c.prepare(
                "SELECT f.id, f.path,
                   (SELECT COUNT(DISTINCT hash) FROM paths WHERE folder_id = f.id),
                   (SELECT COUNT(*) FROM pending_files WHERE folder_id = f.id)
                 FROM folders f ORDER BY f.path",
            )?
            .query_map([], |r| {
                Ok(Folder {
                    id: r.get(0)?,
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    offline: false,
                    photos: r.get::<_, i64>(2)? as u64,
                    pending: r.get::<_, i64>(3)? as u64,
                })
            })?
            .collect::<Result<_, _>>()?)
        })?;
        Ok(rows
            .into_iter()
            .map(|mut f| {
                f.offline = !f.path.exists();
                f
            })
            .collect())
    }

    // ----- scan -----

    pub fn scan(
        &self,
        id: FolderId,
        show_paired_jpegs: bool,
        progress: &dyn Fn(Progress),
        cancel: &AtomicBool,
    ) -> Result<ScanReport, EditError> {
        let root: String = self.with(|c| {
            c.query_row("SELECT path FROM folders WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| arg("folder", "unknown folder id"))
        })?;
        let root = PathBuf::from(root);
        if !root.is_dir() {
            return Err(EditError::FolderMissing {
                path: root.to_string_lossy().into_owned(),
            });
        }
        let listing = list_files(&root, cancel)?;
        let mut rep = ScanReport {
            listed: listing.found.len() as u64,
            unreadable: listing.unreadable,
            cancelled: listing.cancelled,
            ..ScanReport::default()
        };
        let found: Vec<(&Path, FileKind)> = listing
            .found
            .iter()
            .filter(|f| f.kind != FileKind::Raw || f.path.exists())
            .map(|f| (f.path.as_path(), f.kind))
            .collect();
        let pairs = camera_jpegs(&found);
        // ponytail: one commit per row with failpoints on (S11 scan.after_row), else batches of 500 (S04 item 13b).
        let batch = if cfg!(feature = "failpoints") { 1 } else { 500 };
        let total = listing.found.len() as u64;
        let found_at = now();
        if !rep.cancelled {
            for (n, chunk) in listing.found.chunks(batch).enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    rep.cancelled = true;
                    break;
                }
                // a folder removed mid-scan (S04 item 9) stops the scan: nothing more is written
                let alive = self.with(|c| {
                    let tx = write_tx(c)?;
                    if !folder_exists(&tx, id)? {
                        return Ok(false);
                    }
                    for f in chunk {
                        let p = f.path.to_string_lossy();
                        let known: Option<(Option<i64>, Option<i64>)> = tx
                            .query_row(
                                "SELECT size, mtime_ns FROM paths WHERE path = ?1",
                                [p.as_ref()],
                                |r| Ok((r.get(0)?, r.get(1)?)),
                            )
                            .optional()?;
                        if known == Some((Some(f.size), Some(f.mtime))) {
                            tx.execute(
                                "UPDATE paths SET folder_id = ?2, present = 1, seen_at = ?3 WHERE path = ?1",
                                params![p, id, found_at],
                            )?;
                            tx.execute("DELETE FROM pending_files WHERE path = ?1", [p.as_ref()])?;
                            rep.known += 1;
                        } else if !show_paired_jpegs
                            && pairs.get(f.path.as_path()).is_some_and(|r| r.exists())
                        {
                            // its RAW may have appeared after the JPEG was listed on its own
                            tx.execute("DELETE FROM pending_files WHERE path = ?1", [p.as_ref()])?;
                            continue;
                        } else {
                            let new = tx.execute(
                                "INSERT OR IGNORE INTO pending_files(path, folder_id, size, mtime_ns, kind, fail_count, found_at)
                                 VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6)",
                                params![p, id, f.size, f.mtime, f.kind.as_str(), found_at],
                            )?;
                            if new == 0 {
                                tx.execute(
                                    "UPDATE pending_files SET folder_id = ?2, size = ?3, mtime_ns = ?4, kind = ?5 WHERE path = ?1",
                                    params![p, id, f.size, f.mtime, f.kind.as_str()],
                                )?;
                            }
                            rep.new_pending += new as u64;
                        }
                    }
                    tx.commit()?;
                    Ok(true)
                })?;
                if !alive {
                    // E_ARG when it vanished before any write, else stop as cancelled
                    if n == 0 {
                        return Err(arg("folder", "unknown folder id"));
                    }
                    rep.cancelled = true;
                    break;
                }
                failpoint!("scan.after_row");
                progress(Progress {
                    done: ((n + 1) * batch).min(listing.found.len()) as u64,
                    total,
                    current: chunk.last().map(|f| f.path.clone()),
                });
            }
        }
        // items 8 and 19: one transaction, only after a complete listing
        self.with(|c| {
            let tx = write_tx(c)?;
            if !folder_exists(&tx, id)? {
                rep.cancelled = true;
                rep.pending = 0;
                return Ok(());
            }
            if !rep.cancelled && listing.complete {
                let listed: HashSet<String> = listing
                    .found
                    .iter()
                    .map(|f| f.path.to_string_lossy().into_owned())
                    .collect();
                let present: Vec<String> = tx
                    .prepare("SELECT path FROM paths WHERE folder_id = ?1 AND present = 1")?
                    .query_map([id], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                for p in present.iter().filter(|p| !listed.contains(*p)) {
                    tx.execute("UPDATE paths SET present = 0 WHERE path = ?1", [p])?;
                    rep.vanished += 1;
                }
                let pend: Vec<String> = tx
                    .prepare("SELECT path FROM pending_files WHERE folder_id = ?1")?
                    .query_map([id], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                for p in pend.iter().filter(|p| !listed.contains(*p)) {
                    tx.execute("DELETE FROM pending_files WHERE path = ?1", [p])?;
                    rep.vanished += 1;
                }
                tx.execute("DELETE FROM pairs WHERE folder_id = ?1", [id])?;
                for (j, r) in pairs.iter().filter(|(_, r)| r.exists()) {
                    tx.execute(
                        "INSERT OR REPLACE INTO pairs(jpeg_path, raw_path, folder_id) VALUES(?1, ?2, ?3)",
                        params![j.to_string_lossy(), r.to_string_lossy(), id],
                    )?;
                }
            }
            rep.pending = tx.query_row(
                "SELECT COUNT(*) FROM pending_files WHERE folder_id = ?1",
                [id],
                |r| r.get::<_, i64>(0),
            )? as u64;
            tx.commit()?;
            Ok(())
        })?;
        Ok(rep)
    }

    // ----- hashing -----

    fn pending_rows(&self) -> Result<Vec<Pend>, EditError> {
        self.with(|c| {
            Ok(
                c.prepare("SELECT path, folder_id, kind, fail_count FROM pending_files")?
                    .query_map([], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?))
                    })?
                    .collect::<Result<Vec<(String, i64, String, i64)>, _>>()?
                    .into_iter()
                    .map(|(path, folder_id, kind, fail_count)| Pend {
                        kind: FileKind::from_db(&kind)
                            .or_else(|| kind_of(Path::new(&path)))
                            .unwrap_or(FileKind::Raw),
                        path,
                        folder_id,
                        fail_count,
                    })
                    .collect(),
            )
        })
    }

    /// Hash one pending file and move its row (S04 item 13).
    fn hash_one(&self, p: &Pend) -> Result<Hashed, EditError> {
        let path = Path::new(&p.path);
        let fail = |cause: String| -> Result<Hashed, EditError> {
            self.with(|c| {
                c.execute(
                    "UPDATE pending_files SET fail_count = fail_count + 1 WHERE path = ?1",
                    [&p.path],
                )?;
                Ok(())
            })?;
            Ok(Hashed::Failed(cause))
        };
        let m1 = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // A card or drive pulled out keeps its unread photos (S04 item 10); a file gone from a folder that is
                // there is forgotten.
                let away = self
                    .folders_raw()?
                    .iter()
                    .any(|(id, root)| *id == p.folder_id && !root.is_dir());
                if !away {
                    self.with(|c| {
                        c.execute("DELETE FROM pending_files WHERE path = ?1", [&p.path])?;
                        Ok(())
                    })?;
                }
                return Ok(Hashed::Skipped);
            }
            Err(e) => return fail(e.to_string()),
        };
        let hash = match shoot::hash_file(path) {
            Ok(h) => h,
            Err(e) => return fail(e.to_string()),
        };
        // before the second stat, so that a card pulled out here stores no empty metadata
        let meta = read_meta(path);
        failpoint!("hash_pending.mid_stat");
        match std::fs::metadata(path) {
            Ok(m2) if m2.len() == m1.len() && mtime_ns(&m2) == mtime_ns(&m1) => {}
            _ => return Ok(Hashed::Skipped),
        }
        let (size, mtime) = (m1.len() as i64, mtime_ns(&m1));
        failpoint!("hash_pending.before_move");
        let device = &self.device;
        self.with(|c| {
            let tx = c.transaction()?;
            let still: bool = tx
                .query_row(
                    "SELECT 1 FROM pending_files pf JOIN folders f ON f.id = pf.folder_id WHERE pf.path = ?1 AND pf.folder_id = ?2",
                    params![p.path, p.folder_id],
                    |_| Ok(true),
                )
                .optional()?
                .unwrap_or(false);
            if !still {
                return Ok(Hashed::Skipped);
            }
            let t = now();
            tx.execute(
                "INSERT OR IGNORE INTO photos(hash, size, added_at) VALUES(?1, ?2, ?3)",
                params![hash, size, t],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO state(hash, dev_edit, dev_rating, dev_flag) VALUES(?1, ?2, ?2, ?2)",
                params![hash, device],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO photo_meta(hash, kind, captured_at, width, height, orientation, camera, lens, iso, shutter_s, aperture, focal_mm)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    hash,
                    p.kind.as_str(),
                    meta.captured_at,
                    meta.width,
                    meta.height,
                    meta.orientation,
                    meta.camera,
                    meta.lens,
                    meta.iso,
                    meta.shutter_s,
                    meta.aperture,
                    meta.focal_mm
                ],
            )?;
            tx.execute(
                "INSERT INTO paths(path, hash, present, seen_at, size, mtime_ns, folder_id) VALUES(?1, ?2, 1, ?3, ?4, ?5, ?6)
                 ON CONFLICT(path) DO UPDATE SET hash = excluded.hash, present = 1, seen_at = excluded.seen_at,
                   size = excluded.size, mtime_ns = excluded.mtime_ns, folder_id = excluded.folder_id",
                params![p.path, hash, t, size, mtime, p.folder_id],
            )?;
            tx.execute("DELETE FROM pending_files WHERE path = ?1", [&p.path])?;
            tx.commit()?;
            Ok(Hashed::Done(hash))
        })
    }

    pub fn hash_pending(
        &self,
        max_files: usize,
        visible: &[PathBuf],
        on_hashed: &dyn Fn(&Path, &Hash),
        progress: &dyn Fn(Progress),
        cancel: &AtomicBool,
    ) -> Result<HashReport, EditError> {
        if max_files == 0 {
            return Err(arg("max_files", "must be at least 1"));
        }
        let vis: HashSet<&Path> = visible.iter().map(PathBuf::as_path).collect();
        let mut rows = self.pending_rows()?;
        rows.sort_by(|a, b| {
            let key = |p: &Pend| (p.fail_count >= 3, !vis.contains(Path::new(&p.path)));
            key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
        });
        let total = rows.len().min(max_files) as u64;
        let mut rep = HashReport::default();
        for (n, p) in rows.iter().enumerate() {
            if rep.hashed >= max_files as u64 {
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                rep.cancelled = true;
                break;
            }
            // ponytail: one transaction per file; batches of 50 (S04 item 13b) when a measurement asks.
            match self.hash_one(p)? {
                Hashed::Done(h) => {
                    rep.hashed += 1;
                    on_hashed(Path::new(&p.path), &h);
                }
                Hashed::Skipped => {}
                Hashed::Failed(_) => rep
                    .failed
                    .push((PathBuf::from(&p.path), "E_FILE_UNREADABLE".to_string())),
            }
            progress(Progress {
                done: n as u64 + 1,
                total,
                current: Some(PathBuf::from(&p.path)),
            });
        }
        Ok(rep)
    }

    pub fn ensure_hashed(&self, path: &Path) -> Result<Hash, EditError> {
        let shown = path.to_string_lossy().into_owned();
        let kind = kind_of(path).ok_or_else(|| EditError::FormatUnsupported {
            path: shown.clone(),
        })?;
        let canon = std::fs::canonicalize(path).map_err(|_| arg("path", "no such file"))?;
        let meta = std::fs::metadata(&canon).map_err(|_| arg("path", "no such file"))?;
        let cs = canon.to_string_lossy().into_owned();
        let (size, mtime) = (meta.len() as i64, mtime_ns(&meta));
        let known: Option<String> = self.with(|c| {
            Ok(c.query_row(
                "SELECT hash FROM paths WHERE path = ?1 AND size = ?2 AND mtime_ns = ?3",
                params![cs, size, mtime],
                |r| r.get(0),
            )
            .optional()?)
        })?;
        if let Some(h) = known {
            return Ok(h);
        }
        let folder: Option<i64> = self
            .folders_raw()?
            .into_iter()
            .find(|(_, p)| inside(&canon, p))
            .map(|f| f.0);
        let folder_id = folder.ok_or_else(|| arg("path", "outside every added folder"))?;
        self.with(|c| {
            c.execute(
                "INSERT OR IGNORE INTO pending_files(path, folder_id, size, mtime_ns, kind, fail_count, found_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![cs, folder_id, size, mtime, kind.as_str(), now()],
            )?;
            Ok(())
        })?;
        let pend = Pend {
            path: cs,
            folder_id,
            kind,
            fail_count: 0,
        };
        for _ in 0..2 {
            match self.hash_one(&pend)? {
                Hashed::Done(h) => return Ok(h),
                Hashed::Skipped => {}
                Hashed::Failed(cause) => {
                    return Err(EditError::FileUnreadable { path: shown, cause })
                }
            }
        }
        Err(EditError::FileUnreadable {
            path: shown,
            cause: "the file changed while it was being read".to_string(),
        })
    }

    /// A hashed photo's path that holds another file now, which no scan has seen yet: opening it would show one photo
    /// with another's edit.
    pub fn is_replaced(&self, path: &Path) -> Result<bool, EditError> {
        let row: Option<(Option<i64>, Option<i64>)> = self.with(|c| {
            Ok(c.query_row(
                "SELECT size, mtime_ns FROM paths WHERE path = ?1 AND path NOT IN (SELECT path FROM pending_files)",
                [path.to_string_lossy()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
        })?;
        Ok(row.is_some_and(|(size, mtime)| path.exists() && !is_original(path, size, mtime)))
    }

    fn folders_raw(&self) -> Result<Vec<(i64, PathBuf)>, EditError> {
        self.with(|c| {
            Ok(c.prepare("SELECT id, path FROM folders")?
                .query_map([], |r| {
                    Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
                })?
                .collect::<Result<_, _>>()?)
        })
    }

    // ----- query -----

    pub fn query(&self, q: &Query) -> Result<Vec<Item>, EditError> {
        if q.filter.min_rating > 5 {
            return Err(arg("min_rating", "must be 0 to 5"));
        }
        let fps = presets::fingerprints_cached();
        let data = self.with(|c| load_query_data(c))?;
        let exists = |p: &Path| p.exists();
        let mut live_paths: HashSet<&str> = HashSet::new();
        let mut known_paths: HashSet<&str> = HashSet::new();
        for ph in &data.photos {
            for r in data.paths.get(&ph.hash).into_iter().flatten() {
                if r.folder_id.is_some() {
                    known_paths.insert(r.path.as_str());
                    if r.present && exists(Path::new(&r.path)) {
                        live_paths.insert(r.path.as_str());
                    }
                }
            }
        }
        for pf in &data.pending {
            known_paths.insert(pf.path.as_str());
            if exists(Path::new(&pf.path)) {
                live_paths.insert(pf.path.as_str());
            }
        }
        let hide_paired = |jpeg_path: &str| {
            !q.show_paired_jpegs
                && data
                    .pairs
                    .get(jpeg_path)
                    .is_some_and(|(raw, _)| live_paths.contains(raw.as_str()))
        };
        struct Row {
            item: Item,
            time: (i64, u32),
            path: String,
        }
        let mut rows: Vec<Row> = Vec::new();
        for ph in &data.photos {
            let all = data.paths.get(&ph.hash).map_or(&[][..], Vec::as_slice);
            let scope: Vec<&PRow> = all
                .iter()
                .filter(|r| {
                    r.folder_id.is_some() && (q.folder.is_none() || r.folder_id == q.folder)
                })
                .collect();
            let live = |r: &&PRow| is_original(Path::new(&r.path), r.size, r.mtime_ns);
            let on_disk = scope
                .iter()
                .copied()
                .find(live)
                .or_else(|| all.iter().find(live));
            // item 9: a path in the folder that holds the photo now, else any such path; with none, the first present
            // path in the folder, else the first present one, else the first known
            let Some(first) = scope.first().copied() else {
                continue;
            };
            let pick = on_disk
                .or_else(|| scope.iter().copied().find(|r| r.present))
                .or_else(|| all.iter().find(|r| r.present))
                .unwrap_or(first);
            if hide_paired(&pick.path) {
                continue;
            }
            let path = PathBuf::from(&pick.path);
            let kind = ph
                .kind
                .as_deref()
                .and_then(FileKind::from_db)
                .or_else(|| kind_of(&path))
                .unwrap_or(FileKind::Raw);
            let exp = data.exports.get(&ph.hash).map_or(&[][..], Vec::as_slice);
            let item = Item {
                key: ItemKey::Hash(ph.hash.clone()),
                name: file_name(&path),
                path: Some(path),
                kind,
                captured_at: ph.captured_at.clone(),
                rating: ph.rating,
                flag: ph.flag,
                edited: is_edited(&ph.doc_json),
                export_state: export_state_of(exp, hash_stored(&ph.doc_json, &fps)),
                offline: on_disk.is_none(),
                versions: ph.versions,
            };
            let time = capture_sort_key(ph.captured_at.as_deref(), pick.mtime_ns);
            rows.push(Row {
                item,
                time,
                path: pick.path.clone(),
            });
        }
        for pf in &data.pending {
            if q.folder.is_some() && Some(pf.folder_id) != q.folder {
                continue;
            }
            if hide_paired(&pf.path) {
                continue;
            }
            let path = PathBuf::from(&pf.path);
            rows.push(Row {
                item: Item {
                    key: ItemKey::Pending(path.clone()),
                    name: file_name(&path),
                    kind: FileKind::from_db(&pf.kind).unwrap_or(FileKind::Raw),
                    captured_at: None,
                    rating: 0,
                    flag: Flag::None,
                    edited: false,
                    export_state: ExportState::Left,
                    offline: !exists(&path),
                    versions: None,
                    path: Some(path),
                },
                // S04 item 22: a pending photo sorts by its file mtime until it is hashed
                time: mtime_key(Some(pf.mtime_ns)),
                path: pf.path.clone(),
            });
        }
        for (jpeg_path, (raw_path, folder_id)) in &data.pairs {
            if q.folder.is_some() && Some(*folder_id) != q.folder {
                continue;
            }
            if known_paths.contains(jpeg_path.as_str()) || live_paths.contains(raw_path.as_str()) {
                continue;
            }
            let path = PathBuf::from(jpeg_path);
            let Ok(m) = std::fs::metadata(&path) else {
                continue;
            };
            rows.push(Row {
                item: Item {
                    key: ItemKey::Pending(path.clone()),
                    name: file_name(&path),
                    kind: FileKind::Jpeg,
                    captured_at: None,
                    rating: 0,
                    flag: Flag::None,
                    edited: false,
                    export_state: ExportState::Left,
                    offline: false,
                    versions: None,
                    path: Some(path),
                },
                time: mtime_key(Some(mtime_ns(&m))),
                path: jpeg_path.clone(),
            });
        }
        let f = &q.filter;
        rows.retain(|r| {
            let i = &r.item;
            i.rating >= f.min_rating
                && f.flags.as_ref().is_none_or(|v| v.contains(&i.flag))
                && f.edited.is_none_or(|e| e == i.edited)
                && f.export
                    .as_ref()
                    .is_none_or(|v| v.contains(&i.export_state))
                && f.kinds.as_ref().is_none_or(|v| v.contains(&i.kind))
                && f.offline.is_none_or(|o| o == i.offline)
        });
        rows.sort_by(|a, b| match q.sort {
            Sort::CaptureTime => {
                let o = a.time.cmp(&b.time).then_with(|| a.path.cmp(&b.path));
                if q.descending {
                    o.reverse()
                } else {
                    o
                }
            }
            Sort::Name => {
                let o = natural_key(&a.item.name)
                    .cmp(&natural_key(&b.item.name))
                    .then_with(|| a.path.cmp(&b.path));
                if q.descending {
                    o.reverse()
                } else {
                    o
                }
            }
            Sort::Rating => {
                let o = a.item.rating.cmp(&b.item.rating);
                let by_key = if q.descending { o.reverse() } else { o };
                by_key.then_with(|| a.path.cmp(&b.path))
            }
        });
        Ok(rows.into_iter().map(|r| r.item).collect())
    }

    // ----- thumbnails -----

    /// S04 items 24–27. `Edited` of a photo with no edit, of a pending file, or of a document that cannot
    /// be rendered (newer, unreadable, preset not installed) is the `base` thumbnail.
    pub fn thumbnail(&self, key: &ItemKey, kind: ThumbKind) -> Result<PathBuf, EditError> {
        self.thumb(key, kind, THUMB_CAP)
    }

    /// `thumbnail` with another cache cap in bytes, so a test needs no 2 GiB.
    #[cfg(feature = "failpoints")]
    #[doc(hidden)]
    pub fn thumbnail_capped(
        &self,
        key: &ItemKey,
        kind: ThumbKind,
        cap: u64,
    ) -> Result<PathBuf, EditError> {
        self.thumb(key, kind, cap)
    }

    fn thumb(&self, key: &ItemKey, kind: ThumbKind, cap: u64) -> Result<PathBuf, EditError> {
        let dir = self.cache_dir.join("thumbs");
        // each known path with the size and mtime the last scan or hash saw
        type Known = (PathBuf, Option<i64>, Option<i64>);
        let (hash, doc_json, known): (&str, Option<String>, Vec<Known>) = match key {
            ItemKey::Hash(h) => {
                let (doc_json, known) = self.with(|c| {
                    let st = state_row(c, h)?;
                    let known = c
                        .prepare(
                            "SELECT path, size, mtime_ns FROM paths WHERE hash = ?1 ORDER BY present DESC, path",
                        )?
                        .query_map([h], |r| {
                            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?, r.get(2)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok((st.doc_json, known))
                })?;
                (h, doc_json, known)
            }
            ItemKey::Pending(p) => {
                kind_of(p).ok_or_else(|| EditError::FormatUnsupported {
                    path: p.to_string_lossy().into_owned(),
                })?;
                ("", None, vec![(p.clone(), None, None)])
            }
        };
        let paths: Vec<PathBuf> = known.iter().map(|k| k.0.clone()).collect();
        // a hashed photo's original is a path still at the size and mtime its `paths` row has;
        // a changed file is off disk as far as this photo is concerned
        let live: Vec<PathBuf> = known
            .iter()
            .filter(|(p, s, m)| match key {
                ItemKey::Pending(_) => p.exists(),
                ItemKey::Hash(_) => s.is_some() && m.is_some() && is_original(p, *s, *m),
            })
            .map(|k| k.0.clone())
            .collect();
        if kind == ThumbKind::Edited {
            if let Some(out) = edited_thumb(&dir, hash, &doc_json, &live, cap, &self.thumb_bytes) {
                return Ok(out);
            }
        }
        let Some(src) = live.first() else {
            // the original is off disk (an unplugged drive): the `base` made when it was there
            for (p, size, mtime) in &known {
                if let (Some(s), Some(m)) = (size, mtime) {
                    let out = dir.join(base_name(p, *s as u64, *m));
                    if cached(&out) {
                        return Ok(out);
                    }
                }
            }
            return Err(EditError::FileUnreadable {
                path: paths
                    .first()
                    .map_or_else(|| hash.to_string(), |p| p.to_string_lossy().into_owned()),
                cause: "the original is not on disk".to_string(),
            });
        };
        let unreadable = |cause: String| EditError::FileUnreadable {
            path: src.to_string_lossy().into_owned(),
            cause,
        };
        let fkind = kind_of(src).ok_or_else(|| EditError::FormatUnsupported {
            path: src.to_string_lossy().into_owned(),
        })?;
        // item 25: `base` is keyed by path, size and mtime, so it exists before hashing
        let m = std::fs::metadata(src).map_err(|e| unreadable(e.to_string()))?;
        let out = dir.join(base_name(src, m.len(), mtime_ns(&m)));
        if cached(&out) {
            return Ok(out);
        }
        let rgb = {
            let _permit = crate::mem::acquire(crate::mem::Class::Background);
            // another caller may have made it while this one waited for the permit
            if cached(&out) {
                return Ok(out);
            }
            decode_base(src, fkind, THUMB_EDGE)
                .map_err(unreadable)?
                .into_rgb8()
        };
        std::fs::create_dir_all(&dir).map_err(|e| unreadable(e.to_string()))?;
        write_thumb(&rgb, &out).map_err(unreadable)?;
        account(&self.thumb_bytes, &dir, &out, cap);
        Ok(out)
    }

    // ----- state -----

    pub fn state(&self, hash: &str) -> Result<PhotoState, EditError> {
        self.state_and_cursor(hash).map(|s| s.0)
    }

    /// `state` and the history `seq` the cursor is on (`None` = no history yet), read together.
    pub(crate) fn state_and_cursor(
        &self,
        hash: &str,
    ) -> Result<(PhotoState, Option<u64>), EditError> {
        let (st, paths) = self.with(|c| {
            let st = state_row(c, hash)?;
            let paths = c
                .prepare("SELECT path, size, mtime_ns FROM paths WHERE hash = ?1 ORDER BY path")?
                .query_map([hash], |r| {
                    Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?, r.get(2)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((st, paths))
        })?;
        let (mut paths, gone): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|(p, size, mtime)| is_original(p, *size, *mtime));
        let offline = paths.is_empty();
        paths.extend(gone);
        let paths = paths.into_iter().map(|(p, ..)| p).collect();
        let cursor = st.cursor.map(|c| c.max(0) as u64);
        Ok((
            PhotoState {
                hash: hash.to_string(),
                document: load_doc(&st.doc_json),
                rating: st.rating,
                flag: st.flag,
                look_source: st.look_source,
                reason: st.reason,
                rev_edit: st.rev_edit.max(0) as u64,
                rev_rating: st.rev_rating.max(0) as u64,
                rev_flag: st.rev_flag.max(0) as u64,
                paths,
                offline,
            },
            cursor,
        ))
    }

    /// `false` = equal to the current document, no history entry and no revision. With
    /// `origin` `Auto` or `Preset` the look source and reason are still stored in that case.
    pub fn commit(
        &self,
        hash: &str,
        doc: &EditDoc,
        origin: Origin,
        reason: Option<&str>,
    ) -> Result<bool, EditError> {
        doc.validate()?;
        let device = &self.device;
        self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            let current = readable(&st)?;
            // A look chosen by `auto` or by hand is still recorded when it changes nothing in
            // the document: `look_source` and `reason` only; no history entry, no revision.
            let wrote = write_doc(&tx, device, hash, &st, &current, doc, origin, reason)?;
            if wrote.is_some() {
                failpoint!("commit.in_tx");
            }
            tx.commit()?;
            Ok(wrote.is_some())
        })
    }

    /// `commit` for several photos in one transaction (S05 §2.10). A photo that is unknown,
    /// newer, unreadable or whose cursor is not `expect_cursor` is skipped and reported; an invalid
    /// document, a repeated hash or a count outside 1..=5000 fails the batch with nothing written.
    pub fn commit_batch(
        &self,
        items: &[BatchItem],
        origin: Origin,
    ) -> Result<BatchReport, EditError> {
        check_batch(items.iter().map(|i| i.hash.as_str()), items.len())?;
        for it in items {
            it.doc.validate()?;
        }
        self.batch(
            items,
            &HashMap::new(),
            origin,
            |it| it.hash.as_str(),
            |it, _| Planned {
                doc: it.doc.clone(),
                reason: it.reason.clone(),
                expect_cursor: it.expect_cursor,
            },
        )
    }

    /// `commit_batch` where each photo's new document is made from the one the transaction reads
    /// (paste, apply preset: S05 §2.12). Same checks and report.
    pub(crate) fn commit_batch_with(
        &self,
        hashes: &[Hash],
        origin: Origin,
        plan: impl Fn(&EditDoc) -> Planned,
    ) -> Result<BatchReport, EditError> {
        self.replace_batch_with(&[], hashes, origin, plan)
    }

    /// `commit_batch_with` that takes the place of the batch `done` (its report's `changed` list): in one transaction
    /// each photo of `done` first goes back to its edit from before that batch, so `plan` starts from there and one
    /// undo step is left. A photo edited since is skipped (`E_BATCH_STALE`); one of `done` not in `hashes` is left alone.
    pub(crate) fn replace_batch_with(
        &self,
        done: &[(Hash, u64)],
        hashes: &[Hash],
        origin: Origin,
        plan: impl Fn(&EditDoc) -> Planned,
    ) -> Result<BatchReport, EditError> {
        check_batch(hashes.iter().map(String::as_str), hashes.len())?;
        let back = done.iter().map(|(h, seq)| (h.as_str(), *seq)).collect();
        self.batch(hashes, &back, origin, |h| h.as_str(), |_, cur| plan(cur))
    }

    fn batch<I>(
        &self,
        items: &[I],
        back: &HashMap<&str, u64>,
        origin: Origin,
        hash: impl Fn(&I) -> &str,
        plan: impl Fn(&I, &EditDoc) -> Planned,
    ) -> Result<BatchReport, EditError> {
        let device = &self.device;
        let half = items.len().div_ceil(2);
        self.with(|c| {
            let tx = write_tx(c)?;
            let mut rep = BatchReport::default();
            for (n, it) in items.iter().enumerate() {
                let h = hash(it);
                let undone = match back.get(h) {
                    Some(seq) => undo_one(&tx, device, h, *seq)?,
                    None => Outcome::Unchanged,
                };
                let done = match &undone {
                    Outcome::Skipped(code) => Outcome::Skipped(code),
                    _ => batch_one(&tx, device, h, origin, |cur| plan(it, cur))?,
                };
                // Back where it started: the step this call replaces must not stay behind Redo.
                if let (Some(&seq), Outcome::Changed(_), Outcome::Unchanged) =
                    (back.get(h), &undone, &done)
                {
                    steps::drop_steps(&tx, h, "seq = ?2", seq as i64)?;
                }
                match done {
                    Outcome::Changed(seq) => rep.changed.push((h.to_string(), seq)),
                    Outcome::Unchanged => rep.unchanged.push(h.to_string()),
                    Outcome::Skipped(code) => rep
                        .skipped
                        .push((ItemKey::Hash(h.to_string()), code.to_string())),
                }
                if n + 1 == half {
                    failpoint!("commit_batch.mid");
                }
            }
            tx.commit()?;
            Ok(rep)
        })
    }

    /// Undoes a batch (S05 §2.11): `done` is the `changed` list of its report. Each photo whose
    /// cursor is still the `seq` the batch wrote goes back one entry; the others are skipped
    /// (`E_BATCH_STALE`, `E_DOC_NEWER`, `E_DOC_PARSE`). `changed` holds the `seq` now at the cursor.
    pub fn undo_batch(&self, done: &[(Hash, u64)]) -> Result<BatchReport, EditError> {
        check_batch(done.iter().map(|d| d.0.as_str()), done.len())?;
        let device = &self.device;
        let half = done.len().div_ceil(2);
        self.with(|c| {
            let tx = write_tx(c)?;
            let mut rep = BatchReport::default();
            for (n, (h, seq)) in done.iter().enumerate() {
                match undo_one(&tx, device, h, *seq)? {
                    Outcome::Changed(now) => rep.changed.push((h.clone(), now)),
                    Outcome::Unchanged => rep.unchanged.push(h.clone()),
                    Outcome::Skipped(code) => rep
                        .skipped
                        .push((ItemKey::Hash(h.clone()), code.to_string())),
                }
                if n + 1 == half {
                    failpoint!("undo_batch.mid");
                }
            }
            tx.commit()?;
            Ok(rep)
        })
    }

    /// Moves the cursor to the previous unpinned entry. `false` = nothing to undo.
    pub fn undo(&self, hash: &str) -> Result<bool, EditError> {
        self.step(hash, false)
    }

    /// Moves the cursor to the next unpinned entry. `false` = nothing to redo.
    pub fn redo(&self, hash: &str) -> Result<bool, EditError> {
        self.step(hash, true)
    }

    fn step(&self, hash: &str, forward: bool) -> Result<bool, EditError> {
        let sql = if forward {
            "SELECT seq, doc_json FROM history WHERE hash = ?1 AND pinned = 0 AND seq > ?2 ORDER BY seq LIMIT 1"
        } else {
            "SELECT seq, doc_json FROM history WHERE hash = ?1 AND pinned = 0 AND seq < ?2 ORDER BY seq DESC LIMIT 1"
        };
        let device = &self.device;
        self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            readable(&st)?;
            let Some(cursor) = st.cursor else {
                return Ok(false);
            };
            let to: Option<(i64, String)> = tx
                .query_row(sql, params![hash, cursor], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((seq, text)) = to else {
                return Ok(false);
            };
            move_cursor(&tx, hash, &st, device, seq, &text)?;
            tx.commit()?;
            Ok(true)
        })
    }

    /// Commits the implicit document, `origin = reset`. `false` = it is the current one already.
    /// An unreadable stored document is kept first, as a pinned `unreadable` entry.
    pub fn reset(&self, hash: &str) -> Result<bool, EditError> {
        let canon = implicit_text();
        let device = &self.device;
        self.with(|c| {
            let tx = write_tx(c)?;
            let mut st = state_row(&tx, hash)?;
            let mut prior = None;
            match load_doc(&st.doc_json) {
                StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v }),
                StateDoc::Current(cur) => {
                    if cur.to_canonical_json() == canon {
                        return Ok(false);
                    }
                    prior = st
                        .cursor
                        .is_none()
                        .then(|| st.doc_json.clone().unwrap_or_else(implicit_text));
                }
                StateDoc::Unreadable { text } => {
                    insert_pinned(&tx, hash, &text, "unreadable", None, device)?;
                    st.next_seq += 1;
                }
            }
            let a = Append {
                canon: &canon,
                origin: Origin::Reset,
                reason: None,
                prior,
            };
            append_edit(&tx, hash, &st, device, &a)?;
            tx.commit()?;
            Ok(true)
        })
    }

    /// Appends a copy of entry `seq` as the current document, `origin = restore`, as a commit
    /// does. `false` = it equals the current document, nothing written. An unreadable stored
    /// document is left as it is until `reset`.
    pub fn restore(&self, hash: &str, seq: u64) -> Result<bool, EditError> {
        let device = &self.device;
        self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            let current = readable(&st)?;
            let doc = steps::entry(&tx, hash, seq)?.doc;
            let canon = doc.to_canonical_json();
            if current.to_canonical_json() == canon {
                return Ok(false);
            }
            let prior = st
                .cursor
                .is_none()
                .then(|| st.doc_json.clone().unwrap_or_else(implicit_text));
            let a = Append {
                canon: &canon,
                origin: Origin::Restore,
                reason: None,
                prior,
            };
            append_edit(&tx, hash, &st, device, &a)?;
            tx.commit()?;
            Ok(true)
        })
    }

    /// Appends the current document as a pinned entry. `label` is 1 to 80 characters.
    pub fn snapshot(&self, hash: &str, label: &str) -> Result<(), EditError> {
        if !(1..=80).contains(&label.chars().count()) {
            return Err(arg("label", "must be 1 to 80 characters"));
        }
        let device = &self.device;
        self.with(|c| {
            let tx = write_tx(c)?;
            let st = state_row(&tx, hash)?;
            let doc = readable(&st)?;
            insert_pinned(
                &tx,
                hash,
                &doc.to_canonical_json(),
                "snapshot",
                Some(label),
                device,
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Newest first.
    pub fn history(&self, hash: &str) -> Result<Vec<HistoryEntry>, EditError> {
        self.with(|c| {
            let st = state_row(c, hash)?;
            let rows = c
                .prepare(
                    "SELECT seq, origin, label, device, created_at, pinned, doc_json, rev
                     FROM history WHERE hash = ?1 ORDER BY seq DESC",
                )?
                .query_map([hash], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)? != 0,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows
                .into_iter()
                .map(
                    |(seq, origin, label, device, created_at, pinned, text, rev)| {
                        let readable = origin != "unreadable";
                        HistoryEntry {
                            seq: seq.max(0) as u64,
                            is_cursor: st.cursor == Some(seq),
                            document: if readable {
                                load_doc(&Some(text))
                            } else {
                                StateDoc::Unreadable { text }
                            },
                            origin,
                            label,
                            device,
                            created_at,
                            rev: rev.map(|r| r.max(0) as u64),
                            pinned,
                            readable,
                        }
                    },
                )
                .collect())
        })
    }

    pub fn set_rating(&self, hash: &str, rating: u8) -> Result<(), EditError> {
        if rating > 5 {
            return Err(arg("rating", "must be 0 to 5"));
        }
        self.with(|c| {
            let tx = write_tx(c)?;
            write_rating(&tx, &self.device, hash, rating)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// `set_flag` for several photos in one transaction: an unknown hash changes none of them.
    pub fn set_flags(&self, hashes: &[Hash], flag: Flag) -> Result<(), EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            for hash in hashes {
                write_flag(&tx, &self.device, hash, flag)?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn set_flag(&self, hash: &str, flag: Flag) -> Result<(), EditError> {
        self.set_flags(&[hash.to_string()], flag)
    }

    // ----- v1 migration, photo arguments -----

    /// S01 §3.6; see `migrate`.
    pub fn migrate_v1(&self, dry_run: bool) -> Result<MigrationReport, EditError> {
        migrate::run(self, dry_run)
    }

    /// The most recently changed migrated index (`<shoot>.sqlite`), as v1's default shoot.
    fn newest_source(&self) -> Result<Option<String>, EditError> {
        self.with(|c| {
            Ok(c.query_row(
                "SELECT source FROM migration_sources ORDER BY mtime_ns DESC, source DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
        })
    }

    /// The photos of a migrated v1 shoot, in v1 row order, each once. `None` = the most recent
    /// migrated shoot (the rule `resolve_photo` uses for a bare id). A shoot that was never
    /// migrated, or no migrated shoot at all, is `E_ARG`.
    pub fn shoot_photos(&self, shoot: Option<&str>) -> Result<Vec<Hash>, EditError> {
        let source = match shoot {
            Some(s) => format!("{s}.sqlite"),
            None => self
                .newest_source()?
                .ok_or_else(|| arg("shoot", "no migrated shoot"))?,
        };
        self.with(|c| {
            let known = c
                .query_row(
                    "SELECT 1 FROM migration_sources WHERE source = ?1",
                    [&source],
                    |_| Ok(true),
                )
                .optional()?
                .is_some();
            if !known {
                return Err(arg("shoot", "not a migrated shoot"));
            }
            let rows = c
                .prepare(
                    "SELECT hash FROM migrations WHERE source = ?1 AND status = 'ok' AND hash IS NOT NULL
                     ORDER BY rowid",
                )?
                .query_map([&source], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut seen = HashSet::new();
            Ok(rows.into_iter().filter(|h| seen.insert(h.clone())).collect())
        })
    }

    /// What `export` takes when no photo is named, never a reject: the photos of the migrated
    /// shoot `shoot`, or (`None`) of the most recent migrated shoot, or with none migrated every
    /// photo of the added folders.
    pub fn default_selection(&self, shoot: Option<&str>) -> Result<Vec<ItemKey>, EditError> {
        let hashes = match (shoot, self.newest_source()?) {
            (None, None) => {
                let q = Query {
                    filter: Filter {
                        flags: Some(vec![Flag::None, Flag::Pick]),
                        ..Default::default()
                    },
                    ..Default::default()
                };
                return Ok(self.query(&q)?.into_iter().map(|i| i.key).collect());
            }
            _ => self.shoot_photos(shoot)?,
        };
        let mut keys = Vec::new();
        for h in hashes {
            if self.state(&h)?.flag != Flag::Reject {
                keys.push(ItemKey::Hash(h));
            }
        }
        Ok(keys)
    }

    /// S01 §3.5 "CLI": 64 lower-case hex is a hash; `<shoot>/<id>`, or a bare v1 `<id>` with
    /// `shoot`, goes through `migrations`; anything else is a file path.
    pub fn resolve_photo(&self, photo: &str, shoot: Option<&str>) -> Result<Hash, EditError> {
        let is_hash = photo.len() == 64
            && photo
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if is_hash {
            let known = self.with(|c| {
                Ok(
                    c.query_row("SELECT 1 FROM photos WHERE hash = ?1", [photo], |_| {
                        Ok(true)
                    })
                    .optional()?
                    .unwrap_or(false),
                )
            })?;
            return if known {
                Ok(photo.to_string())
            } else {
                Err(EditError::PhotoUnknown {
                    hash: photo.to_string(),
                })
            };
        }
        let via_index = |shoot: &str, id: &str| -> Result<Option<Hash>, EditError> {
            self.with(|c| {
                let source = format!("{shoot}.sqlite");
                let migrated = c
                    .query_row(
                        "SELECT 1 FROM migration_sources WHERE source = ?1",
                        [&source],
                        |_| Ok(true),
                    )
                    .optional()?
                    .is_some();
                if !migrated {
                    return Ok(None);
                }
                let hash: Option<Option<String>> = c
                    .query_row(
                        "SELECT hash FROM migrations WHERE source = ?1 AND row_id = ?2 AND status = 'ok'",
                        params![source, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                hash.flatten()
                    .map(Some)
                    .ok_or_else(|| arg("photo", "no such photo in that shoot"))
            })
        };
        if let Some((s, id)) = photo.split_once('/') {
            if let Some(h) = via_index(s, id)? {
                return Ok(h);
            }
        } else if let Some(s) = shoot {
            return via_index(s, photo)?.ok_or_else(|| arg("shoot", "not a migrated shoot"));
        } else {
            // v1's default: the most recently changed index (`shoot::open_shoot(None)`)
            if let Some(src) = self.newest_source()? {
                let name = src.strip_suffix(".sqlite").unwrap_or(&src);
                return via_index(name, photo)?.ok_or_else(|| arg("shoot", "not a migrated shoot"));
            }
        }
        let path = std::path::absolute(photo).map_err(|_| arg("photo", "not a photo"))?;
        if !path.exists() {
            return Err(arg("photo", "no such photo or file"));
        }
        match self.ensure_hashed(&path) {
            // not in an added folder: a path the migration recorded still names its photo
            Err(EditError::Arg { .. }) => {
                let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                let known: Option<String> = self.with(|c| {
                    Ok(c.query_row(
                        "SELECT hash FROM paths WHERE path IN (?1, ?2) ORDER BY path = ?2 DESC LIMIT 1",
                        params![path.to_string_lossy(), canon.to_string_lossy()],
                        |r| r.get(0),
                    )
                    .optional()?)
                })?;
                known.ok_or_else(|| arg("path", "outside every added folder"))
            }
            other => other,
        }
    }

    // ----- exports -----

    /// S01 §3.4. `None` while the document's preset is not installed; a newer or unreadable
    /// document gives its error.
    pub fn edit_hash(&self, hash: &str) -> Result<Option<String>, EditError> {
        let raw = self.with(|c| Ok(state_row(c, hash)?.doc_json))?;
        hash_stored(&raw, &presets::fingerprints())
    }

    /// The same hash for a document in hand (`export::run` renders and records from one value).
    pub fn edit_hash_of(&self, doc: &EditDoc) -> Option<String> {
        hash_doc(doc, &presets::fingerprints())
    }

    pub fn export_state(&self, hash: &str) -> Result<ExportState, EditError> {
        let (raw, rows) = self.with(|c| {
            let st = state_row(c, hash)?;
            let rows = c
                .prepare(
                    "SELECT edit_hash, state = 'done' FROM exports WHERE hash = ?1 AND slot IS NULL",
                )?
                .query_map([hash], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<(Option<String>, bool)>, _>>()?;
            Ok((st.doc_json, rows))
        })?;
        Ok(export_state_of(
            &rows,
            hash_stored(&raw, &presets::fingerprints()),
        ))
    }

    /// S06 §2.8: the photos whose current document references the preset `id` (any version). A photo
    /// with no stored document has the implicit one; history is not counted.
    pub fn preset_usage(&self, id: &str) -> Result<u64, EditError> {
        let docs: Vec<Option<String>> = self.with(|c| {
            Ok(c.prepare("SELECT doc_json FROM state")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?)
        })?;
        let uses = |d: &EditDoc| {
            d.preset
                .as_deref()
                .and_then(|r| r.split('@').next())
                .is_some_and(|x| x == id)
        };
        Ok(docs
            .iter()
            .filter(|raw| matches!(load_doc(raw), StateDoc::Current(d) if uses(&d)))
            .count() as u64)
    }

    pub fn export_counts(&self) -> Result<Counts, EditError> {
        let data = self.with(|c| load_query_data(c))?;
        let fps = presets::fingerprints();
        let mut n = Counts::default();
        for ph in &data.photos {
            let exp = data.exports.get(&ph.hash).map_or(&[][..], Vec::as_slice);
            n.total += 1;
            match export_state_of(exp, hash_stored(&ph.doc_json, &fps)) {
                ExportState::Left => n.left += 1,
                ExportState::Changed => n.changed += 1,
                ExportState::Exported => n.exported += 1,
            }
        }
        Ok(n)
    }

    /// Upserts a `done` row; the S08 columns stay NULL.
    pub fn mark_exported(&self, hash: &str, path: &Path, edit_hash: &str) -> Result<(), EditError> {
        self.with(|c| {
            let tx = c.transaction()?;
            state_row(&tx, hash)?;
            tx.execute(
                "INSERT INTO exports(hash, path, edit_hash, exported_at, state) VALUES(?1, ?2, ?3, ?4, 'done')
                 ON CONFLICT(hash, path) DO UPDATE SET edit_hash = excluded.edit_hash, exported_at = excluded.exported_at,
                   format = NULL, width = NULL, height = NULL, quality = NULL, bytes = NULL, metadata = NULL,
                   enlarge = NULL, format_v = NULL, file_hash = NULL, state = 'done', tmp = NULL, slot = NULL",
                params![hash, path.to_string_lossy(), edit_hash, now()],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// S08 §3.2: `mark_exported` plus the §3.4 columns. Zero numbers and an empty `file_hash` are stored as NULL.
    pub fn record_export(
        &self,
        hash: &str,
        path: &Path,
        edit_hash: &str,
        meta: ExportMeta,
    ) -> Result<(), EditError> {
        failpoint!(
            "record_export.before_row",
            EditError::LibraryIo {
                cause: "failpoint record_export.before_row".to_string()
            }
        );
        let nz = |n: u64| (n > 0).then_some(n as i64);
        self.with(|c| {
            let tx = c.transaction()?;
            state_row(&tx, hash)?;
            tx.execute(
                "INSERT INTO exports(hash, path, edit_hash, exported_at, format, width, height, quality, bytes, metadata,
                   enlarge, format_v, file_hash, state, tmp, slot)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT(hash, path) DO UPDATE SET edit_hash = excluded.edit_hash, exported_at = excluded.exported_at,
                   format = excluded.format, width = excluded.width, height = excluded.height, quality = excluded.quality,
                   bytes = excluded.bytes, metadata = excluded.metadata, enlarge = excluded.enlarge,
                   format_v = excluded.format_v, file_hash = excluded.file_hash, state = excluded.state, tmp = excluded.tmp,
                   slot = excluded.slot",
                params![
                    hash,
                    path.to_string_lossy(),
                    // "" is NULL: a restored row without an edit hash shows as changed
                    (!edit_hash.is_empty()).then_some(edit_hash),
                    now(),
                    meta.format.as_str(),
                    nz(u64::from(meta.width)),
                    nz(u64::from(meta.height)),
                    nz(u64::from(meta.quality)),
                    nz(meta.bytes),
                    meta.metadata.as_str(),
                    meta.enlarge,
                    meta.format_v,
                    (!meta.file_hash.is_empty()).then_some(meta.file_hash),
                    match meta.state {
                        ExportRowState::Writing => "writing",
                        ExportRowState::Done => "done",
                    },
                    meta.tmp,
                    meta.slot
                ],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn delete_export(&self, hash: &str, path: &Path) -> Result<(), EditError> {
        self.with(|c| {
            c.execute(
                "DELETE FROM exports WHERE hash = ?1 AND path = ?2",
                params![hash, path.to_string_lossy()],
            )?;
            Ok(())
        })
    }

    pub fn export_rows(&self) -> Result<Vec<ExportRow>, EditError> {
        self.export_rows_where(None)
    }

    /// The `exports` rows of one photo.
    pub fn export_rows_for(&self, hash: &str) -> Result<Vec<ExportRow>, EditError> {
        self.export_rows_where(Some(hash))
    }

    fn export_rows_where(&self, only: Option<&str>) -> Result<Vec<ExportRow>, EditError> {
        self.with(|c| {
            Ok(c.prepare(
                "SELECT hash, path, edit_hash, exported_at, format, width, height, quality, bytes, metadata, enlarge,
                   format_v, file_hash, state, tmp, slot FROM exports WHERE ?1 IS NULL OR hash = ?1 ORDER BY hash, path",
            )?
            .query_map([only], |r| {
                let format: Option<String> = r.get(4)?;
                let metadata: Option<String> = r.get(9)?;
                let state: String = r.get(13)?;
                Ok(ExportRow {
                    hash: r.get(0)?,
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    edit_hash: r.get(2)?,
                    exported_at: r.get(3)?,
                    meta: ExportMeta {
                        format: format.as_deref().map_or(ExportFormat::Jpeg, ExportFormat::from_db),
                        width: r.get::<_, Option<u32>>(5)?.unwrap_or(0),
                        height: r.get::<_, Option<u32>>(6)?.unwrap_or(0),
                        quality: r.get::<_, Option<u8>>(7)?.unwrap_or(0),
                        bytes: r.get::<_, Option<i64>>(8)?.unwrap_or(0).max(0) as u64,
                        metadata: metadata.as_deref().map_or(MetadataMode::All, MetadataMode::from_db),
                        enlarge: r.get(10)?,
                        format_v: r.get::<_, Option<u32>>(11)?.unwrap_or(0),
                        file_hash: r.get::<_, Option<String>>(12)?.unwrap_or_default(),
                        state: if state == "writing" {
                            ExportRowState::Writing
                        } else {
                            ExportRowState::Done
                        },
                        tmp: r.get(14)?,
                        slot: r.get(15)?,
                    },
                })
            })?
            .collect::<Result<_, _>>()?)
        })
    }

    /// Every `paths` row, present or not: the originals an export target could replace (S08 §2 item 6).
    pub fn all_paths(&self) -> Result<Vec<PathBuf>, EditError> {
        self.with(|c| {
            Ok(c.prepare("SELECT path FROM paths")?
                .query_map([], |r| r.get::<_, String>(0).map(PathBuf::from))?
                .collect::<Result<Vec<PathBuf>, _>>()?)
        })
    }

    /// The `paths` rows whose file name equals `name` when both are lower-cased (a target's name against the
    /// originals, S08 §2 item 6). An ASCII name is narrowed in SQL (`LIKE` ignores ASCII case); any other
    /// name scans every row.
    pub fn paths_named(&self, name: &str) -> Result<Vec<PathBuf>, EditError> {
        let want = name.to_lowercase();
        let rows: Vec<String> = self.with(|c| {
            let mut st;
            let q = if name.is_ascii() {
                let like = format!(
                    "%/{}",
                    name.replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                );
                st = c.prepare("SELECT path FROM paths WHERE path LIKE ?1 ESCAPE '\\'")?;
                st.query_map([like], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                st = c.prepare("SELECT path FROM paths")?;
                st.query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            Ok(q)
        })?;
        Ok(rows
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase() == want)
            })
            .collect())
    }

    /// `(width, height, orientation)` of a hashed photo as `photo_meta` holds them; `None` when the
    /// size is unknown (0). Export compares a row's size against what the settings would give.
    pub fn photo_size(&self, hash: &str) -> Result<Option<(u32, u32, u16)>, EditError> {
        self.with(|c| {
            let r = c
                .query_row(
                    "SELECT width, height, orientation FROM photo_meta WHERE hash = ?1",
                    [hash],
                    |r| {
                        Ok((
                            r.get::<_, u32>(0)?,
                            r.get::<_, u32>(1)?,
                            r.get::<_, u16>(2)?,
                        ))
                    },
                )
                .optional()?;
            Ok(r.filter(|(w, h, _)| *w > 0 && *h > 0))
        })
    }

    /// `captured_at` of a hashed photo (`{date}` in export names).
    pub fn captured_at(&self, hash: &str) -> Result<Option<String>, EditError> {
        self.with(|c| {
            Ok(c.query_row(
                "SELECT captured_at FROM photo_meta WHERE hash = ?1",
                [hash],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
        })
    }
}

// ---------- query data ----------

struct PhotoRow {
    hash: String,
    doc_json: Option<String>,
    rating: u8,
    flag: Flag,
    kind: Option<String>,
    captured_at: Option<String>,
    versions: Option<u32>,
}

struct PRow {
    path: String,
    present: bool,
    folder_id: Option<i64>,
    size: Option<i64>,
    mtime_ns: Option<i64>,
}

struct PendRow {
    path: String,
    folder_id: i64,
    kind: String,
    mtime_ns: i64,
}

struct QueryData {
    photos: Vec<PhotoRow>,
    paths: HashMap<String, Vec<PRow>>,
    pairs: HashMap<String, (String, i64)>,
    exports: HashMap<String, Vec<(Option<String>, bool)>>,
    pending: Vec<PendRow>,
}

fn load_query_data(c: &Connection) -> Result<QueryData, EditError> {
    let photos = c
        .prepare(
            "SELECT p.hash, s.doc_json, s.rating, s.flag, m.kind, m.captured_at,
               NULLIF((SELECT COUNT(*) FROM versions v WHERE v.hash = p.hash), 0)
             FROM photos p JOIN state s ON s.hash = p.hash LEFT JOIN photo_meta m ON m.hash = p.hash ORDER BY p.hash",
        )?
        .query_map([], |r| {
            Ok(PhotoRow {
                hash: r.get(0)?,
                doc_json: r.get(1)?,
                rating: r.get::<_, i64>(2)?.clamp(0, 5) as u8,
                flag: Flag::from_db(&r.get::<_, String>(3)?),
                kind: r.get(4)?,
                captured_at: r.get(5)?,
                versions: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut paths: HashMap<String, Vec<PRow>> = HashMap::new();
    // a path with a pending row is a changed file: it shows as the pending item until it is hashed
    let mut st = c.prepare(
        "SELECT hash, path, present, folder_id, size, mtime_ns FROM paths
         WHERE path NOT IN (SELECT path FROM pending_files) ORDER BY path",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            PRow {
                path: r.get(1)?,
                present: r.get::<_, i64>(2)? != 0,
                folder_id: r.get(3)?,
                size: r.get(4)?,
                mtime_ns: r.get(5)?,
            },
        ))
    })?;
    for row in rows {
        let (h, p) = row?;
        paths.entry(h).or_default().push(p);
    }
    let pairs = c
        .prepare("SELECT jpeg_path, raw_path, folder_id FROM pairs")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, i64>(2)?),
            ))
        })?
        .collect::<Result<HashMap<_, _>, _>>()?;
    let mut exports: HashMap<String, Vec<(Option<String>, bool)>> = HashMap::new();
    let mut st =
        c.prepare("SELECT hash, edit_hash, state = 'done' FROM exports WHERE slot IS NULL")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            (r.get::<_, Option<String>>(1)?, r.get::<_, bool>(2)?),
        ))
    })?;
    for row in rows {
        let (h, e) = row?;
        exports.entry(h).or_default().push(e);
    }
    let pending = c
        .prepare(
            "SELECT p.path, p.folder_id, p.kind, p.mtime_ns FROM pending_files p
             JOIN folders f ON f.id = p.folder_id ORDER BY p.path",
        )?
        .query_map([], |r| {
            Ok(PendRow {
                path: r.get(0)?,
                folder_id: r.get(1)?,
                kind: r.get(2)?,
                mtime_ns: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(QueryData {
        photos,
        paths,
        pairs,
        exports,
        pending,
    })
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Directory plus lower-cased stem: the pairing key of item 19.
fn stem_key(p: &Path) -> (PathBuf, String) {
    (
        p.parent().map(Path::to_path_buf).unwrap_or_default(),
        p.file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
    )
}

/// Item 19: a JPEG with a same-stem RAW in the same directory is that RAW's camera JPEG (JPEG → RAW). `scan` and the
/// card import (`shoot::list_card`) share this rule.
pub(crate) fn camera_jpegs<'a>(files: &[(&'a Path, FileKind)]) -> HashMap<&'a Path, &'a Path> {
    let mut raws: HashMap<(PathBuf, String), Vec<&'a Path>> = HashMap::new();
    for (p, _) in files.iter().filter(|(_, k)| *k == FileKind::Raw) {
        raws.entry(stem_key(p)).or_default().push(*p);
    }
    files
        .iter()
        .filter(|(_, k)| *k == FileKind::Jpeg)
        .filter_map(|(p, _)| {
            let raw = raws
                .get(&stem_key(p))?
                .iter()
                .min_by_key(|r| (raw_rank(r), **r))?;
            Some((*p, *raw))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod view_tests {
    use super::*;

    #[test]
    fn grid_options_query_combines_chips_and_smart_lists() {
        let all = GridOptions::default().query(None);
        assert_eq!(all.filter, Filter::default());
        assert!(!all.show_paired_jpegs);

        let chips = GridOptions {
            kept: true,
            rejected: true,
            edited: true,
            exported: true,
            min_rating: 3,
            sort: Sort::Rating,
            descending: true,
            ..GridOptions::default()
        }
        .query(Some(7));
        assert_eq!(chips.folder, Some(7));
        assert_eq!((chips.sort, chips.descending), (Sort::Rating, true));
        assert_eq!(chips.filter.flags, Some(vec![Flag::Pick, Flag::Reject]));
        assert_eq!(chips.filter.edited, Some(true));
        assert_eq!(chips.filter.export, Some(vec![ExportState::Exported]));
        assert_eq!(chips.filter.min_rating, 3);

        // A smart list's terms win over the Edited chip; Unedited keeps the Exported chip.
        let unedited = GridOptions {
            edited: true,
            exported: true,
            smart: Some(Smart::Unedited),
            ..GridOptions::default()
        }
        .query(None);
        assert_eq!(unedited.filter.edited, Some(false));
        assert_eq!(unedited.filter.export, Some(vec![ExportState::Exported]));

        let unexported = GridOptions {
            exported: true,
            smart: Some(Smart::Unexported),
            ..GridOptions::default()
        }
        .query(None);
        assert_eq!(unexported.filter.edited, Some(true));
        assert_eq!(
            unexported.filter.export,
            Some(vec![ExportState::Left, ExportState::Changed])
        );
    }

    fn temp_lib(tag: &str) -> (Library, PathBuf) {
        static N: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "rawflow-core-lib-{}-{}-{tag}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        let photos = root.join("photos");
        std::fs::create_dir_all(&photos).unwrap();
        (lib, photos)
    }

    fn write_jpeg(path: &Path, seed: u8, mtime_secs: u64) {
        let img = image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([
                seed.wrapping_add(x as u8),
                seed.wrapping_mul(3).wrapping_add(y as u8),
                seed,
            ])
        });
        img.save_with_format(path, image::ImageFormat::Jpeg)
            .unwrap();
        let t = UNIX_EPOCH + Duration::from_secs(mtime_secs);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    #[test]
    fn capture_time_sort_normalises_mixed_formats_and_breaks_ties_in_sort_direction() {
        let (lib, photos) = temp_lib("capture-sort");
        // 2026-03-05T00:00:00Z = 1_772_668_800
        let base = 1_772_668_800u64;
        write_jpeg(&photos.join("early_exif.jpg"), 1, base + 15 * 3600);
        write_jpeg(&photos.join("tz_offset.jpg"), 2, base + 15 * 3600);
        write_jpeg(&photos.join("tie_a.jpg"), 3, base + 15 * 3600);
        write_jpeg(&photos.join("tie_b.jpg"), 4, base + 15 * 3600);
        write_jpeg(&photos.join("bad_date.jpg"), 5, base + 11 * 3600); // fallback mtime 11:00
        write_jpeg(&photos.join("pend_mtime.jpg"), 6, base + 10 * 3600 + 1800); // pending 10:30

        let id = lib.add_folder(&photos).unwrap();
        lib.scan(id, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();

        let set_cap = |name: &str, cap: &str| {
            let h = lib.ensure_hashed(&photos.join(name)).unwrap();
            lib.with(|c| {
                c.execute(
                    "UPDATE photo_meta SET captured_at = ?2 WHERE hash = ?1",
                    params![h, cap],
                )?;
                Ok(())
            })
            .unwrap();
        };
        set_cap("early_exif.jpg", "2026:03:05 09:00:00");
        set_cap("tz_offset.jpg", "2026-03-05T11:30:00+02:00"); // 09:30 UTC
        set_cap("tie_a.jpg", "2026-03-05T10:00:00");
        set_cap("tie_b.jpg", "2026:03:05 10:00:00Z"); // tied with tie_a at 10:00 UTC
        set_cap("bad_date.jpg", "0000:00:00 00:00:00"); // unparsable -> mtime 11:00 UTC

        let asc: Vec<String> = lib
            .query(&Query {
                sort: Sort::CaptureTime,
                descending: false,
                ..Query::default()
            })
            .unwrap()
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(
            asc,
            [
                "early_exif.jpg",
                "tz_offset.jpg",
                "tie_a.jpg",
                "tie_b.jpg",
                "pend_mtime.jpg",
                "bad_date.jpg",
            ]
        );

        let desc: Vec<String> = lib
            .query(&Query {
                sort: Sort::CaptureTime,
                descending: true,
                ..Query::default()
            })
            .unwrap()
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(
            desc,
            [
                "bad_date.jpg",
                "pend_mtime.jpg",
                "tie_b.jpg",
                "tie_a.jpg",
                "tz_offset.jpg",
                "early_exif.jpg",
            ]
        );
    }

    #[test]
    fn paired_jpeg_is_shown_when_its_raw_is_offline_or_missing_from_library() {
        let (lib, photos) = temp_lib("paired-offline");
        let raw1 = photos.join("DSC1.ARW");
        let jpg1 = photos.join("dsc1.jpg");
        std::fs::write(&raw1, b"not-a-raw-1").unwrap();
        write_jpeg(&jpg1, 1, 1_772_668_800);

        let id = lib.add_folder(&photos).unwrap();
        lib.scan(id, true, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        lib.hash_pending(10, &[], &|_, _| {}, &|_| {}, &AtomicBool::new(false))
            .unwrap();

        let q_hide = Query {
            show_paired_jpegs: false,
            sort: Sort::Name,
            ..Query::default()
        };
        let names = |q: &Query| -> Vec<String> {
            lib.query(q).unwrap().into_iter().map(|i| i.name).collect()
        };

        // Both online and in the library: paired JPEG is hidden.
        assert_eq!(names(&q_hide), ["DSC1.ARW"]);

        // RAW goes offline on disk (without re-scanning): paired JPEG is shown alongside offline RAW.
        let raw1_bytes = std::fs::read(&raw1).unwrap();
        std::fs::remove_file(&raw1).unwrap();
        assert_eq!(names(&q_hide), ["DSC1.ARW", "dsc1.jpg"]);

        // RAW file returns on disk, then its library rows are removed while `pairs` still names it:
        // paired JPEG is shown because its RAW is missing from the library.
        std::fs::write(&raw1, &raw1_bytes).unwrap();
        assert_eq!(names(&q_hide), ["DSC1.ARW"]);
        let raw1_str = raw1.to_string_lossy().into_owned();
        lib.with(|c| {
            c.execute("DELETE FROM paths WHERE path = ?1", [&raw1_str])?;
            Ok(())
        })
        .unwrap();
        assert_eq!(names(&q_hide), ["dsc1.jpg"]);

        // Also when scanned with `show_paired_jpegs = false` (so the JPEG only had a `pairs` row)
        // and the RAW later goes offline before or after re-scanning.
        let (lib2, photos2) = temp_lib("paired-scan-false");
        let raw2 = photos2.join("DSC2.ARW");
        let jpg2 = photos2.join("dsc2.jpg");
        std::fs::write(&raw2, b"not-a-raw-2").unwrap();
        write_jpeg(&jpg2, 2, 1_772_668_900);
        let id2 = lib2.add_folder(&photos2).unwrap();
        lib2.scan(id2, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        let names2 = || -> Vec<String> {
            lib2.query(&q_hide)
                .unwrap()
                .into_iter()
                .map(|i| i.name)
                .collect()
        };
        assert_eq!(names2(), ["DSC2.ARW"]);
        std::fs::remove_file(&raw2).unwrap();
        assert_eq!(names2(), ["DSC2.ARW", "dsc2.jpg"]);
        lib2.scan(id2, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(names2(), ["dsc2.jpg"]);
    }
}
