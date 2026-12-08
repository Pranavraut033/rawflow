// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 library (S01 §3.4–3.5, S04 §3): `library.db`, folders, scan, hashing, query, thumbnails, state, exports.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
// ponytail: Phase 1 slice. Not built yet: v1 migration (`migrate_v1`, Phase 2), the library lock
// (`E_LIBRARY_BUSY`), undo/redo/restore/snapshot/history/reset (Phase 2), `remove_folder`, merging a
// parent over added folders, schema migrations, the 2 GiB thumbnail cap and `edited` thumbnails.

use crate::edit::{implicit, EditDoc, EditError, Loaded};
use crate::export::{ExportFormat, MetadataMode};
use crate::failpoint;
use crate::index::PIPELINE_VERSION;
use crate::{presets, shoot};
use rusqlite::{params, Connection, OptionalExtension};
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
        EditError::LibraryIo {
            cause: e.to_string(),
        }
    }
}

fn io_err(e: impl std::fmt::Display) -> EditError {
    EditError::LibraryIo {
        cause: e.to_string(),
    }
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
#[serde(rename_all = "snake_case")]
pub enum Flag {
    None,
    Pick,
    Reject,
}

impl Flag {
    fn as_db(self) -> &'static str {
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
#[serde(rename_all = "snake_case")]
pub enum ExportState {
    Left,
    Changed,
    Exported,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ItemKey {
    Hash(String),
    Pending(PathBuf),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    CaptureTime,
    Name,
    Rating,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
pub struct Query {
    pub folder: Option<FolderId>,
    pub sort: Sort,
    pub descending: bool,
    pub show_paired_jpegs: bool,
    pub filter: Filter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Folder {
    pub id: FolderId,
    pub path: PathBuf,
    pub offline: bool,
    pub photos: u64,
    pub pending: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
pub struct HashReport {
    pub hashed: u64,
    pub failed: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub current: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ThumbKind {
    Base,
    Edited,
}

/// S01 §3.4 origins. Only the unpinned ones; the pinned ones belong to Phase 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
        }
    }
}

/// The stored document as `state` reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
    pub paths: Vec<PathBuf>,
    pub offline: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Counts {
    pub total: u64,
    pub exported: u64,
    pub left: u64,
    pub changed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExportRowState {
    Writing,
    Done,
}

/// S08 §3.2. In `mark_exported` rows (and rows made before S08) the numbers read back as 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExportRow {
    pub hash: String,
    pub path: PathBuf,
    pub edit_hash: Option<String>,
    pub exported_at: String,
    pub meta: ExportMeta,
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

fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    iso_utc(secs)
}

fn mtime_ns(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64)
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
";

// ---------- file metadata ----------

struct FileMeta {
    width: u32,
    height: u32,
    orientation: u16,
    captured_at: Option<String>,
    camera: Option<String>,
    lens: Option<String>,
    iso: Option<u32>,
    shutter_s: Option<f64>,
    aperture: Option<f64>,
    focal_mm: Option<f64>,
}

impl Default for FileMeta {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            orientation: 1,
            captured_at: None,
            camera: None,
            lens: None,
            iso: None,
            shutter_s: None,
            aperture: None,
            focal_mm: None,
        }
    }
}

fn ratio(r: &rawler::formats::tiff::Rational) -> Option<f64> {
    (r.d != 0 && r.n != 0).then(|| f64::from(r.n) / f64::from(r.d))
}

fn raw_meta(path: &Path) -> Option<FileMeta> {
    use rawler::decoders::RawDecodeParams;
    let src = rawler::rawsource::RawSource::new(path).ok()?;
    let dec = rawler::get_decoder(&src).ok()?;
    let params = RawDecodeParams::default();
    let md = dec.raw_metadata(&src, &params).ok()?;
    let (width, height) = dec
        .raw_image(&src, &params, true)
        .map_or((0, 0), |i| (i.width as u32, i.height as u32));
    let e = &md.exif;
    // "2026:03:05 10:00:00" -> "2026-03-05T10:00:00"
    let captured_at = e.date_time_original.as_ref().map(|s| {
        s.trim()
            .replacen(':', "-", 2)
            .replacen(' ', "T", 1)
            .to_string()
    });
    let lens = e
        .lens_model
        .clone()
        .or_else(|| md.lens.as_ref().map(|l| l.lens_model.clone()));
    Some(FileMeta {
        width,
        height,
        orientation: e.orientation.filter(|o| (1..=8).contains(o)).unwrap_or(1),
        captured_at,
        camera: (!md.model.is_empty()).then(|| md.model.clone()),
        lens,
        iso: e.iso_speed_ratings.map(u32::from).or(e.iso_speed),
        shutter_s: e.exposure_time.as_ref().and_then(ratio),
        aperture: e.fnumber.as_ref().and_then(ratio),
        focal_mm: e.focal_length.as_ref().and_then(ratio),
    })
}

fn orientation_exif(o: image::metadata::Orientation) -> u16 {
    use image::metadata::Orientation as O;
    match o {
        O::NoTransforms => 1,
        O::FlipHorizontal => 2,
        O::Rotate180 => 3,
        O::FlipVertical => 4,
        O::Rotate90FlipH => 5,
        O::Rotate90 => 6,
        O::Rotate270FlipH => 7,
        O::Rotate270 => 8,
    }
}

fn image_meta(path: &Path) -> Option<FileMeta> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (width, height) = dec.dimensions();
    Some(FileMeta {
        width,
        height,
        orientation: dec.orientation().map_or(1, orientation_exif),
        ..FileMeta::default()
    })
}

/// A decoder that panics on a damaged file gives the defaults, as an unreadable one does.
fn read_meta(path: &Path, kind: FileKind) -> FileMeta {
    std::panic::catch_unwind(|| match kind {
        FileKind::Raw => raw_meta(path),
        _ => image_meta(path),
    })
    .ok()
    .flatten()
    .unwrap_or_default()
}

// ---------- documents and hashes ----------

fn load_doc(raw: &Option<String>) -> StateDoc {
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
fn hash_doc(doc: &EditDoc, fps: &HashMap<String, String>) -> Option<String> {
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

pub struct Library {
    conn: Mutex<Connection>,
    device: String,
    cache_dir: PathBuf,
}

struct StateRow {
    doc_json: Option<String>,
    next_seq: i64,
    rating: u8,
    flag: Flag,
    look_source: String,
    reason: Option<String>,
    rev_edit: i64,
    rev_rating: i64,
    rev_flag: i64,
}

fn state_row(c: &Connection, hash: &str) -> Result<StateRow, EditError> {
    c.query_row(
        "SELECT doc_json, next_seq, rating, flag, look_source, reason, rev_edit, rev_rating, rev_flag
         FROM state WHERE hash = ?1",
        [hash],
        |r| {
            Ok(StateRow {
                doc_json: r.get(0)?,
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
                stack.push(path);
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

/// The unedited picture of a file: a RAW's embedded preview, or the decoded image; upright.
fn decode_base(path: &Path, kind: FileKind) -> Result<image::DynamicImage, String> {
    std::panic::catch_unwind(|| -> Result<image::DynamicImage, String> {
        if kind == FileKind::Raw {
            use rawler::decoders::RawDecodeParams;
            let src = rawler::rawsource::RawSource::new(path).map_err(|e| e.to_string())?;
            let dec = rawler::get_decoder(&src).map_err(|e| e.to_string())?;
            let p = RawDecodeParams::default();
            let img = dec
                .preview_image(&src, &p)
                .ok()
                .flatten()
                .or_else(|| dec.thumbnail_image(&src, &p).ok().flatten())
                .or_else(|| dec.full_image(&src, &p).ok().flatten())
                .ok_or("no embedded preview")?;
            let o = dec
                .raw_metadata(&src, &p)
                .ok()
                .and_then(|m| m.exif.orientation)
                .unwrap_or(1);
            Ok(orient(img, o))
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
            let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
            img.apply_orientation(o);
            Ok(img)
        }
    })
    .unwrap_or_else(|_| Err("decoder failed".to_string()))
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
        std::fs::create_dir_all(dir).map_err(io_err)?;
        let conn = Connection::open(dir.join("library.db"))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.execute_batch(SCHEMA)?;
        let version: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match version.map(|v| v.parse::<u32>()) {
            Some(Ok(v)) if v > 1 => return Err(EditError::LibraryNewer { version: v }),
            Some(Ok(_)) => {}
            Some(Err(_)) => return Err(io_err("meta.schema_version is not a number")),
            None => {
                conn.execute(
                    "INSERT OR IGNORE INTO meta(key, value) VALUES('schema_version', '1')",
                    [],
                )?;
            }
        }
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('device_id', ?1)",
            [new_device_id()],
        )?;
        let device: String =
            conn.query_row("SELECT value FROM meta WHERE key='device_id'", [], |r| {
                r.get(0)
            })?;
        Ok(Library {
            conn: Mutex::new(conn),
            device,
            cache_dir: cache_dir.to_path_buf(),
        })
    }

    pub fn device_id(&self) -> &str {
        &self.device
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run `f` on the connection. One lock per call: `f` must not call another `Library` method.
    fn with<R>(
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
            let tx = c.transaction()?;
            let rows: Vec<(i64, String)> = tx
                .prepare("SELECT id, path FROM folders")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (id, p) in rows {
                let p = PathBuf::from(p);
                if p == canon {
                    return Ok(id);
                }
                // ponytail: a parent of an added folder is refused too; merging them is later (S04 item 4).
                if inside(&canon, &p) || inside(&p, &canon) {
                    let (path, parent) = if inside(&canon, &p) {
                        (&canon, &p)
                    } else {
                        (&p, &canon)
                    };
                    return Err(EditError::FolderNested {
                        path: path.to_string_lossy().into_owned(),
                        parent: parent.to_string_lossy().into_owned(),
                    });
                }
            }
            tx.execute(
                "INSERT INTO folders(path, added_at) VALUES(?1, ?2)",
                params![canon.to_string_lossy(), now()],
            )?;
            let id = tx.last_insert_rowid();
            tx.commit()?;
            Ok(id)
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
        // item 19: a JPEG with a same-stem RAW in the same directory is that RAW's camera JPEG
        let mut raws: HashMap<(PathBuf, String), Vec<&Path>> = HashMap::new();
        for f in listing.found.iter().filter(|f| f.kind == FileKind::Raw) {
            raws.entry(stem_key(&f.path)).or_default().push(&f.path);
        }
        let mut pairs: HashMap<&Path, &Path> = HashMap::new();
        for f in listing.found.iter().filter(|f| f.kind == FileKind::Jpeg) {
            if let Some(list) = raws.get(&stem_key(&f.path)) {
                if let Some(raw) = list.iter().min_by_key(|p| (raw_rank(p), **p)) {
                    pairs.insert(&f.path, raw);
                }
            }
        }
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
                self.with(|c| {
                    let tx = c.transaction()?;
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
                        } else if !show_paired_jpegs && pairs.contains_key(f.path.as_path()) {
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
                    Ok(())
                })?;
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
            let tx = c.transaction()?;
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
                for (j, r) in &pairs {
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
                self.with(|c| {
                    c.execute("DELETE FROM pending_files WHERE path = ?1", [&p.path])?;
                    Ok(())
                })?;
                return Ok(Hashed::Skipped);
            }
            Err(e) => return fail(e.to_string()),
        };
        let hash = match shoot::hash_file(path) {
            Ok(h) => h,
            Err(e) => return fail(e.to_string()),
        };
        match std::fs::metadata(path) {
            Ok(m2) if m2.len() == m1.len() && mtime_ns(&m2) == mtime_ns(&m1) => {}
            _ => return Ok(Hashed::Skipped),
        }
        let (size, mtime) = (m1.len() as i64, mtime_ns(&m1));
        let meta = read_meta(path, p.kind);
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
        let fps = presets::fingerprints();
        let data = self.with(|c| load_query_data(c))?;
        let exists = |p: &Path| p.exists();
        struct Row {
            item: Item,
            time: String,
            pending: bool,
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
            let Some(pick) = scope.iter().find(|r| r.present).or(scope.first()) else {
                continue;
            };
            if !q.show_paired_jpegs && data.pairs.contains(&pick.path) {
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
                offline: !all.iter().any(|r| exists(Path::new(&r.path))),
            };
            let time = ph.captured_at.clone().unwrap_or_else(|| {
                pick.mtime_ns
                    .map_or(String::new(), |n| iso_utc(n / 1_000_000_000))
            });
            rows.push(Row {
                item,
                time,
                pending: false,
                path: pick.path.clone(),
            });
        }
        for pf in &data.pending {
            if q.folder.is_some() && Some(pf.folder_id) != q.folder {
                continue;
            }
            if !q.show_paired_jpegs && data.pairs.contains(&pf.path) {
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
                    path: Some(path),
                },
                time: String::new(),
                pending: true,
                path: pf.path.clone(),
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
        rows.sort_by(|a, b| {
            let by_key = match q.sort {
                // pending rows come after the known times, by name
                Sort::CaptureTime => a.pending.cmp(&b.pending).then_with(|| {
                    let o = if a.pending {
                        natural_key(&a.item.name).cmp(&natural_key(&b.item.name))
                    } else {
                        a.time.cmp(&b.time)
                    };
                    if q.descending {
                        o.reverse()
                    } else {
                        o
                    }
                }),
                Sort::Name => {
                    let o = natural_key(&a.item.name).cmp(&natural_key(&b.item.name));
                    if q.descending {
                        o.reverse()
                    } else {
                        o
                    }
                }
                Sort::Rating => {
                    let o = a.item.rating.cmp(&b.item.rating);
                    if q.descending {
                        o.reverse()
                    } else {
                        o
                    }
                }
            };
            by_key.then_with(|| a.path.cmp(&b.path))
        });
        Ok(rows.into_iter().map(|r| r.item).collect())
    }

    // ----- thumbnails -----

    pub fn thumbnail(&self, key: &ItemKey, kind: ThumbKind) -> Result<PathBuf, EditError> {
        // ponytail: `Edited` returns the base thumbnail in Phase 1; the 2 GiB LRU cap (S04 item 27) is later.
        let _ = kind;
        let dir = self.cache_dir.join("thumbs");
        let (name, src): (String, Option<PathBuf>) = match key {
            ItemKey::Hash(h) => {
                let paths = self.with(|c| {
                    let known: bool = c
                        .query_row("SELECT 1 FROM photos WHERE hash = ?1", [h], |_| Ok(true))
                        .optional()?
                        .unwrap_or(false);
                    if !known {
                        return Err(EditError::PhotoUnknown { hash: h.clone() });
                    }
                    Ok(c.prepare(
                        "SELECT path FROM paths WHERE hash = ?1 ORDER BY present DESC, path",
                    )?
                    .query_map([h], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?)
                })?;
                let src = paths.into_iter().map(PathBuf::from).find(|p| p.exists());
                (h.clone(), src)
            }
            ItemKey::Pending(p) => {
                kind_of(p).ok_or_else(|| EditError::FormatUnsupported {
                    path: p.to_string_lossy().into_owned(),
                })?;
                let m = std::fs::metadata(p).map_err(|e| EditError::FileUnreadable {
                    path: p.to_string_lossy().into_owned(),
                    cause: e.to_string(),
                })?;
                let mut h = blake3::Hasher::new();
                h.update(p.to_string_lossy().as_bytes());
                h.update(&m.len().to_le_bytes());
                h.update(&mtime_ns(&m).to_le_bytes());
                (h.finalize().to_hex().to_string(), Some(p.clone()))
            }
        };
        let out = dir.join(format!("{name}.jpg"));
        if image::open(&out).is_ok() {
            return Ok(out);
        }
        let src = src.ok_or_else(|| EditError::FileUnreadable {
            path: name.clone(),
            cause: "the original is not on disk".to_string(),
        })?;
        let unreadable = |cause: String| EditError::FileUnreadable {
            path: src.to_string_lossy().into_owned(),
            cause,
        };
        let fkind = kind_of(&src).ok_or_else(|| EditError::FormatUnsupported {
            path: src.to_string_lossy().into_owned(),
        })?;
        let img = decode_base(&src, fkind).map_err(unreadable)?;
        let rgb = img
            .resize(512, 512, image::imageops::FilterType::Triangle)
            .into_rgb8();
        std::fs::create_dir_all(&dir).map_err(|e| unreadable(e.to_string()))?;
        let tmp = dir.join(format!("{name}.jpg.tmp"));
        jpeg_encoder::Encoder::new_file(&tmp, 85)
            .and_then(|e| {
                e.encode(
                    rgb.as_raw(),
                    rgb.width() as u16,
                    rgb.height() as u16,
                    jpeg_encoder::ColorType::Rgb,
                )
            })
            .map_err(|e| unreadable(e.to_string()))?;
        std::fs::rename(&tmp, &out).map_err(|e| unreadable(e.to_string()))?;
        Ok(out)
    }

    // ----- state -----

    pub fn state(&self, hash: &str) -> Result<PhotoState, EditError> {
        let (st, paths) = self.with(|c| {
            let st = state_row(c, hash)?;
            let paths = c
                .prepare("SELECT path FROM paths WHERE hash = ?1 ORDER BY path")?
                .query_map([hash], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((st, paths))
        })?;
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let offline = !paths.iter().any(|p| p.exists());
        Ok(PhotoState {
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
        })
    }

    /// `false` = equal to the current document, nothing written.
    pub fn commit(
        &self,
        hash: &str,
        doc: &EditDoc,
        origin: Origin,
        reason: Option<&str>,
    ) -> Result<bool, EditError> {
        doc.validate()?;
        let canon = doc.to_canonical_json();
        let device = &self.device;
        self.with(|c| {
            let tx = c.transaction()?;
            let st = state_row(&tx, hash)?;
            match load_doc(&st.doc_json) {
                StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v }),
                StateDoc::Unreadable { .. } => return Err(EditError::DocParse),
                StateDoc::Current(cur) if cur.to_canonical_json() == canon => return Ok(false),
                StateDoc::Current(_) => {}
            }
            let seq = st.next_seq;
            let rev = st.rev_edit + 1;
            let (look_source, reason) = match origin {
                Origin::Auto => ("auto".to_string(), reason.map(str::to_string)),
                Origin::Preset => ("manual".to_string(), reason.map(str::to_string)),
                Origin::Reset => ("default".to_string(), None),
                _ => (st.look_source, st.reason),
            };
            tx.execute(
                "INSERT INTO history(hash, seq, doc_json, origin, label, device, rev, doc_hash, pinned, created_at)
                 VALUES(?1, ?2, ?3, ?4, NULL, ?5, NULL, NULL, 0, ?6)",
                params![hash, seq, canon, origin.as_str(), device, now()],
            )?;
            tx.execute(
                "UPDATE state SET doc_json = ?2, cursor = ?3, next_seq = ?4, rev_edit = ?5, dev_edit = ?6,
                   vv_edit = json_set(vv_edit, '$.\"' || ?6 || '\"', ?5), look_source = ?7, reason = ?8 WHERE hash = ?1",
                params![
                    hash,
                    canon,
                    seq,
                    seq + 1,
                    rev,
                    device,
                    look_source,
                    reason
                ],
            )?;
            failpoint!("commit.in_tx");
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn set_rating(&self, hash: &str, rating: u8) -> Result<(), EditError> {
        if rating > 5 {
            return Err(arg("rating", "must be 0 to 5"));
        }
        let device = &self.device;
        self.with(|c| {
            let tx = c.transaction()?;
            let st = state_row(&tx, hash)?;
            if st.rating == rating {
                return Ok(());
            }
            let rev = st.rev_rating + 1;
            tx.execute(
                "UPDATE state SET rating = ?2, rev_rating = ?3, dev_rating = ?4,
                   vv_rating = json_set(vv_rating, '$.\"' || ?4 || '\"', ?3) WHERE hash = ?1",
                params![hash, rating, rev, device],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn set_flag(&self, hash: &str, flag: Flag) -> Result<(), EditError> {
        let device = &self.device;
        self.with(|c| {
            let tx = c.transaction()?;
            let st = state_row(&tx, hash)?;
            if st.flag == flag {
                return Ok(());
            }
            let rev = st.rev_flag + 1;
            tx.execute(
                "UPDATE state SET flag = ?2, rev_flag = ?3, dev_flag = ?4,
                   vv_flag = json_set(vv_flag, '$.\"' || ?4 || '\"', ?3) WHERE hash = ?1",
                params![hash, flag.as_db(), rev, device],
            )?;
            tx.commit()?;
            Ok(())
        })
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
                .prepare("SELECT edit_hash, state = 'done' FROM exports WHERE hash = ?1")?
                .query_map([hash], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<(Option<String>, bool)>, _>>()?;
            Ok((st.doc_json, rows))
        })?;
        Ok(export_state_of(
            &rows,
            hash_stored(&raw, &presets::fingerprints()),
        ))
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
                   enlarge = NULL, format_v = NULL, file_hash = NULL, state = 'done', tmp = NULL",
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
                   enlarge, format_v, file_hash, state, tmp)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(hash, path) DO UPDATE SET edit_hash = excluded.edit_hash, exported_at = excluded.exported_at,
                   format = excluded.format, width = excluded.width, height = excluded.height, quality = excluded.quality,
                   bytes = excluded.bytes, metadata = excluded.metadata, enlarge = excluded.enlarge,
                   format_v = excluded.format_v, file_hash = excluded.file_hash, state = excluded.state, tmp = excluded.tmp",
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
                    meta.tmp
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
        self.with(|c| {
            Ok(c.prepare(
                "SELECT hash, path, edit_hash, exported_at, format, width, height, quality, bytes, metadata, enlarge,
                   format_v, file_hash, state, tmp FROM exports ORDER BY hash, path",
            )?
            .query_map([], |r| {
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
                    },
                })
            })?
            .collect::<Result<_, _>>()?)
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
}

struct PRow {
    path: String,
    present: bool,
    folder_id: Option<i64>,
    mtime_ns: Option<i64>,
}

struct PendRow {
    path: String,
    folder_id: i64,
    kind: String,
}

struct QueryData {
    photos: Vec<PhotoRow>,
    paths: HashMap<String, Vec<PRow>>,
    pairs: HashSet<String>,
    exports: HashMap<String, Vec<(Option<String>, bool)>>,
    pending: Vec<PendRow>,
}

fn load_query_data(c: &Connection) -> Result<QueryData, EditError> {
    let photos = c
        .prepare(
            "SELECT p.hash, s.doc_json, s.rating, s.flag, m.kind, m.captured_at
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
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut paths: HashMap<String, Vec<PRow>> = HashMap::new();
    // a path with a pending row is a changed file: it shows as the pending item until it is hashed
    let mut st = c.prepare(
        "SELECT hash, path, present, folder_id, mtime_ns FROM paths
         WHERE path NOT IN (SELECT path FROM pending_files) ORDER BY path",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            PRow {
                path: r.get(1)?,
                present: r.get::<_, i64>(2)? != 0,
                folder_id: r.get(3)?,
                mtime_ns: r.get(4)?,
            },
        ))
    })?;
    for row in rows {
        let (h, p) = row?;
        paths.entry(h).or_default().push(p);
    }
    let pairs = c
        .prepare("SELECT jpeg_path FROM pairs")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    let mut exports: HashMap<String, Vec<(Option<String>, bool)>> = HashMap::new();
    let mut st = c.prepare("SELECT hash, edit_hash, state = 'done' FROM exports")?;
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
        .prepare("SELECT path, folder_id, kind FROM pending_files ORDER BY path")?
        .query_map([], |r| {
            Ok(PendRow {
                path: r.get(0)?,
                folder_id: r.get(1)?,
                kind: r.get(2)?,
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
