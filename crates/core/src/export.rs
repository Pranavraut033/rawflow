// SPDX-License-Identifier: GPL-3.0-or-later
//! Export (S08 §3.1–3.4), Phase 1 subset: JPEG only, `plan` then a serial `run`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
// ponytail: Phase 1 slice. Not built yet: `Tiff16`/`Png16`, `enlarge`, `E_EXPORT_WOULD_OVERWRITE` (an original
// in `dest` is a foreign file and gets `-2`), the `.rawflow-export.lock` (`E_EXPORT_BUSY`), per-destination
// pending beyond "reuse this photo's done path", parallel `jobs`. A changed edit is rendered and recorded as
// it is now (not `E_EXPORT_PLAN`); `E_EXPORT_PLAN` is for an item that does not match the library or `dest`.

use crate::edit::{self, EditError};
use crate::failpoint;
use crate::library::{
    iso_utc, kind_of, ExportMeta, ExportRow, ExportRowState, ExportState, FileKind, ItemKey,
    Library, Progress, StateDoc,
};
use crate::render::{self, RenderError};
use crate::shoot;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Jpeg,
    Tiff16,
    Png16,
}

impl ExportFormat {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Tiff16 => "tiff16",
            Self::Png16 => "png16",
        }
    }

    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "tiff16" => Self::Tiff16,
            "png16" => Self::Png16,
            _ => Self::Jpeg,
        }
    }

    fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Tiff16 => "tif",
            Self::Png16 => "png",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MetadataMode {
    #[default]
    All,
    NoGps,
    None,
}

impl MetadataMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::NoGps => "no_gps",
            Self::None => "none",
        }
    }

    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "no_gps" => Self::NoGps,
            "none" => Self::None,
            _ => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Resize {
    #[default]
    Original,
    LongEdge(u32),
}

/// S12 owns the rules; Phase 1 accepts only `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Enlarge {
    #[default]
    None,
    Factor {
        factor: u8,
        method: String,
    },
    LongEdge {
        long_edge: u32,
        method: String,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Pending,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct ExportSettings {
    pub dest: PathBuf,
    pub format: ExportFormat,
    pub quality: u8,
    pub resize: Resize,
    pub enlarge: Enlarge,
    pub name: String,
    pub metadata: MetadataMode,
    pub scope: Scope,
    pub jobs: u8,
}

impl Default for ExportSettings {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self {
            dest: PathBuf::new(),
            format: ExportFormat::Jpeg,
            quality: 90,
            resize: Resize::Original,
            enlarge: Enlarge::None,
            name: "{name}".to_string(),
            metadata: MetadataMode::All,
            scope: Scope::Pending,
            jobs: (cores / 2).clamp(1, 4) as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Action {
    Write,
    Overwrite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PlanItem {
    pub hash: String,
    pub source_path: PathBuf,
    pub target_path: PathBuf,
    pub action: Action,
    pub edit_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExportPlan {
    pub settings: ExportSettings,
    pub items: Vec<PlanItem>,
    pub skipped: Vec<(ItemKey, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExportReport {
    pub written: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
    pub stopped: Option<String>,
}

/// S08 §3.3. `Library` keeps the inner code.
#[derive(Debug, Clone, PartialEq)]
pub enum ExportError {
    Dest { dest: String },
    DiskFull,
    WouldOverwrite { path: String },
    Offline,
    Name { why: String },
    Plan,
    Setting { name: String, why: String },
    Busy,
    Library(EditError),
}

impl ExportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Dest { .. } => "E_EXPORT_DEST",
            Self::DiskFull => "E_EXPORT_DISK_FULL",
            Self::WouldOverwrite { .. } => "E_EXPORT_WOULD_OVERWRITE",
            Self::Offline => "E_EXPORT_OFFLINE",
            Self::Name { .. } => "E_EXPORT_NAME",
            Self::Plan => "E_EXPORT_PLAN",
            Self::Setting { .. } => "E_EXPORT_SETTING",
            Self::Busy => "E_EXPORT_BUSY",
            Self::Library(e) => e.code(),
        }
    }
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dest { dest } => {
                write!(f, "Choose another folder; rawflow cannot write to {dest}.")
            }
            Self::DiskFull => write!(f, "The disk is full."),
            Self::WouldOverwrite { path } => {
                write!(
                    f,
                    "{path} would replace an original. Choose another folder or name."
                )
            }
            Self::Offline => write!(
                f,
                "The original is not on disk. Reconnect it and export again."
            ),
            Self::Name { why } => write!(f, "The file name pattern is not valid: {why}."),
            Self::Plan => write!(f, "This photo was edited after the plan. Export again."),
            Self::Setting { name, why } => write!(f, "{name}: {why}."),
            Self::Busy => write!(f, "An export to this folder is already running."),
            Self::Library(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<EditError> for ExportError {
    fn from(e: EditError) -> Self {
        Self::Library(e)
    }
}

fn setting(name: &str, why: &str) -> ExportError {
    ExportError::Setting {
        name: name.to_string(),
        why: why.to_string(),
    }
}

fn validate_settings(s: &ExportSettings) -> Result<(), ExportError> {
    if !(1..=100).contains(&s.quality) {
        return Err(setting("quality", "must be 1 to 100"));
    }
    if let Resize::LongEdge(n) = s.resize {
        if !(256..=20000).contains(&n) {
            return Err(setting("resize", "the long edge must be 256 to 20000 px"));
        }
    }
    if !(1..=8).contains(&s.jobs) {
        return Err(setting("jobs", "must be 1 to 8"));
    }
    if s.format != ExportFormat::Jpeg {
        return Err(setting("format", "only jpeg can be exported yet"));
    }
    if s.enlarge != Enlarge::None {
        return Err(setting("enlarge", "not available yet"));
    }
    Ok(())
}

fn check_dest(dest: &Path) -> Result<(), ExportError> {
    let ok = !dest.as_os_str().is_empty()
        && std::fs::metadata(dest).is_ok_and(|m| m.is_dir() && !m.permissions().readonly());
    ok.then_some(()).ok_or_else(|| ExportError::Dest {
        dest: dest.to_string_lossy().into_owned(),
    })
}

/// The template with its tokens filled; the result must be one valid file name (S08 §2 item 5).
fn fill_name(
    t: &str,
    name: &str,
    seq: usize,
    date: &str,
    preset: &str,
) -> Result<String, ExportError> {
    let bad = |why: &str| ExportError::Name {
        why: why.to_string(),
    };
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(rest.get(..i).unwrap_or_default());
        let c = rest.get(i..).unwrap_or_default();
        let Some(j) = c.find('}').filter(|_| c.starts_with('{')) else {
            return Err(bad("unmatched brace"));
        };
        match c.get(1..j).unwrap_or_default() {
            "name" => out.push_str(name),
            "seq" => out.push_str(&format!("{seq:04}")),
            "date" => out.push_str(date),
            "preset" => out.push_str(preset),
            other => return Err(bad(&format!("unknown token {{{other}}}"))),
        }
        rest = c.get(j + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    if out.is_empty() || out == "." || out == ".." {
        return Err(bad("empty or reserved name"));
    }
    if out.contains(['/', '\\', '\0']) {
        return Err(bad("a name cannot contain / \\ or NUL"));
    }
    if out.len() > 200 {
        return Err(bad("longer than 200 bytes"));
    }
    Ok(out)
}

fn lower_names(dir: &Path) -> HashSet<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

fn lower_file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// A file this photo exported before and nobody changed since: its row's `file_hash` equals the file's.
/// A `writing` row counts too, for a crashed run that the next `run` will repair: its target is ours when it
/// holds the new file (renamed, not yet `done`) or the previous file recorded in the row's `tmp` (`prev=`).
fn is_ours(path: &Path, hash: &str, rows: &[ExportRow]) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(now) = shoot::hash_file(path) else {
        return false;
    };
    rows.iter().any(|r| {
        r.hash == hash
            && r.path == path
            && !r.meta.file_hash.is_empty()
            && match r.meta.state {
                ExportRowState::Done => r.meta.file_hash == now,
                ExportRowState::Writing => {
                    r.meta.file_hash == now
                        || r.meta
                            .tmp
                            .as_deref()
                            .and_then(|t| split_tmp(t).1)
                            .is_some_and(|p| p == now)
                }
            }
    })
}

/// First free `<base>.<ext>`, `<base>-2.<ext>`, …; names compare lower-cased. Our own unchanged file is reused.
fn pick_target(
    dest: &Path,
    base: &str,
    ext: &str,
    hash: &str,
    rows: &[ExportRow],
    existing: &HashSet<String>,
    used: &HashSet<String>,
) -> (PathBuf, Action) {
    let mut n = 1u32;
    loop {
        let file = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}-{n}.{ext}")
        };
        let path = dest.join(&file);
        let lname = file.to_lowercase();
        n += 1;
        if used.contains(&lname) {
            continue;
        }
        if !existing.contains(&lname) {
            return (path, Action::Write);
        }
        if is_ours(&path, hash, rows) {
            return (path, Action::Overwrite);
        }
    }
}

enum Outcome {
    Item(Box<PlanItem>),
    Skip(String),
    Drop,
}

fn is_library_failure(e: &EditError) -> bool {
    matches!(e, EditError::LibraryIo { .. } | EditError::LibraryBusy)
}

/// Writes nothing. Per-photo problems go to `skipped`; a library failure fails the plan.
pub fn plan(
    lib: &Library,
    keys: &[ItemKey],
    s: &ExportSettings,
) -> Result<ExportPlan, ExportError> {
    validate_settings(s)?;
    fill_name(&s.name, "x", 1, "2000-01-01", "none")?;
    check_dest(&s.dest)?;
    let rows = lib.export_rows()?;
    let existing = lower_names(&s.dest);
    let mut used = HashSet::new();
    let mut seen = HashSet::new();
    let mut out = ExportPlan {
        settings: s.clone(),
        items: Vec::new(),
        skipped: Vec::new(),
    };
    for key in keys {
        let hash = match key {
            ItemKey::Hash(h) => h.clone(),
            ItemKey::Pending(p) => match lib.ensure_hashed(p) {
                Ok(h) => h,
                Err(e) if is_library_failure(&e) => return Err(e.into()),
                Err(e) => {
                    out.skipped.push((key.clone(), e.code().to_string()));
                    continue;
                }
            },
        };
        if !seen.insert(hash.clone()) {
            continue;
        }
        match plan_one(lib, &hash, s, &rows, &existing, &used, out.items.len() + 1)? {
            Outcome::Item(item) => {
                used.insert(lower_file_name(&item.target_path));
                out.items.push(*item);
            }
            Outcome::Skip(code) => out.skipped.push((key.clone(), code)),
            Outcome::Drop => {}
        }
    }
    Ok(out)
}

fn plan_one(
    lib: &Library,
    hash: &str,
    s: &ExportSettings,
    rows: &[ExportRow],
    existing: &HashSet<String>,
    used: &HashSet<String>,
    seq: usize,
) -> Result<Outcome, ExportError> {
    let st = match lib.state(hash) {
        Ok(st) => st,
        Err(e) if is_library_failure(&e) => return Err(e.into()),
        Err(e) => return Ok(Outcome::Skip(e.code().to_string())),
    };
    if s.scope == Scope::Pending && lib.export_state(hash)? == ExportState::Exported {
        return Ok(Outcome::Drop);
    }
    let skip = |c: &str| Ok(Outcome::Skip(c.to_string()));
    let Some(source) = st.paths.iter().find(|p| p.exists()) else {
        return skip("E_EXPORT_OFFLINE");
    };
    // ponytail: JPEG/PNG/TIFF sources need S02 decode of non-RAW.
    if kind_of(source) != Some(FileKind::Raw) {
        return skip("E_FORMAT_UNSUPPORTED");
    }
    let doc = match st.document {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return skip("E_DOC_NEWER"),
        StateDoc::Unreadable { .. } => return skip("E_DOC_PARSE"),
    };
    let Some(edit_hash) = lib.edit_hash_of(&doc) else {
        return skip("E_PRESET_MISSING");
    };
    // S08 §2 item 8: a photo that already has a done export in `dest` goes to that same path,
    // whatever the template yields now, so `{seq}` or `{preset}` changing never leaves a twin.
    let reuse = rows
        .iter()
        .filter(|r| {
            r.hash == hash
                && r.meta.state == ExportRowState::Done
                && r.meta.format == s.format
                && r.path.parent() == Some(s.dest.as_path())
        })
        .max_by(|a, b| a.exported_at.cmp(&b.exported_at))
        .and_then(|r| {
            let lname = lower_file_name(&r.path);
            let there = r.path.exists();
            let free = !used.contains(&lname)
                && if there {
                    is_ours(&r.path, hash, rows)
                } else {
                    !existing.contains(&lname)
                };
            free.then(|| {
                let action = if there {
                    Action::Overwrite
                } else {
                    Action::Write
                };
                (r.path.clone(), action)
            })
        });
    let (target_path, action) = match reuse {
        Some(x) => x,
        None => {
            let stem = source
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let date = match lib
                .captured_at(hash)?
                .and_then(|c| c.get(..10).map(str::to_string))
            {
                Some(d) => d,
                // ponytail: UTC date of the file's mtime; the local time zone needs a tz source.
                None => std::fs::metadata(source)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|d| iso_utc(d.as_secs() as i64).get(..10).map(str::to_string))
                    .unwrap_or_default(),
            };
            let preset = doc
                .preset
                .as_deref()
                .map_or("none", |p| p.split('@').next().unwrap_or(p));
            // a name that is bad for this photo only (a long stem) skips this photo
            let base = match fill_name(&s.name, &stem, seq, &date, preset) {
                Ok(b) => b,
                Err(e) => return skip(e.code()),
            };
            pick_target(&s.dest, &base, s.format.ext(), hash, rows, existing, used)
        }
    };
    Ok(Outcome::Item(Box::new(PlanItem {
        hash: hash.to_string(),
        source_path: source.clone(),
        target_path,
        action,
        edit_hash,
    })))
}

/// How one photo of a run ended badly.
enum Fail {
    /// This photo only, with its code.
    Photo(String),
    /// The run stops with this code (disk full, or the library failed while recording).
    Stop(String),
    /// The library failed before anything was written for this photo: the run fails.
    Lib(EditError),
}

fn lib_fail(e: EditError) -> Fail {
    if is_library_failure(&e) {
        Fail::Lib(e)
    } else {
        Fail::Photo(e.code().to_string())
    }
}

/// A `record_export` failure: a library I/O code stops the run (S08 §4), another code fails the photo.
fn rec_fail(e: EditError) -> Fail {
    if is_library_failure(&e) {
        Fail::Stop(e.code().to_string())
    } else {
        Fail::Photo(e.code().to_string())
    }
}

fn code_fail(code: String) -> Fail {
    if code == "E_EXPORT_DISK_FULL" {
        Fail::Stop(code)
    } else {
        Fail::Photo(code)
    }
}

fn full(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::StorageFull || e.raw_os_error() == Some(28)
}

fn io_fail(e: &std::io::Error, code: &str) -> Fail {
    code_fail(if full(e) {
        "E_EXPORT_DISK_FULL".to_string()
    } else {
        code.to_string()
    })
}

fn render_fail(e: &(dyn std::error::Error + 'static)) -> Fail {
    if let Some(r) = e.downcast_ref::<RenderError>() {
        return match r {
            RenderError::Io(cause) if cause.contains("No space left") => {
                Fail::Stop("E_EXPORT_DISK_FULL".to_string())
            }
            _ => Fail::Photo(r.code().to_string()),
        };
    }
    match e.downcast_ref::<std::io::Error>() {
        Some(io) => io_fail(io, "E_RENDER_IO"),
        None => Fail::Photo("E_RENDER_IO".to_string()),
    }
}

fn plan_fail() -> Fail {
    Fail::Photo(ExportError::Plan.code().to_string())
}

// The `tmp` column of a `writing` row holds the temp path; for a re-export it also holds the file hash of
// the previous `done` file at that path (`<tmp>\nprev=<hash>`). The row for (hash, path) is overwritten by
// the `writing` row, so without this a crash between `writing` and the rename would orphan the old file:
// repair could not tell it is ours. With it, repair restores a `done` row for the old file.
const PREV: &str = "\nprev=";

fn tmp_field(tmp: &Path, prev: Option<&str>) -> String {
    match prev {
        Some(h) => format!("{}{PREV}{h}", tmp.to_string_lossy()),
        None => tmp.to_string_lossy().into_owned(),
    }
}

fn split_tmp(s: &str) -> (&str, Option<&str>) {
    match s.rsplit_once(PREV) {
        Some((t, h)) => (t, Some(h)),
        None => (s, None),
    }
}

/// `<name>.<8 hex run id>.rawflow-tmp` directly in `dir`: the only temp names `run` ever removes.
fn is_run_tmp(p: &Path, dir: &Path) -> bool {
    p.parent() == Some(dir)
        && p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".rawflow-tmp"))
            .and_then(|rest| rest.rsplit_once('.'))
            .is_some_and(|(stem, id)| {
                !stem.is_empty() && id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit())
            })
}

/// `std::fs::hard_link`; the `export.no_hard_link` failpoint makes it fail as on exFAT, for the fallback tests.
fn hard_link(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(feature = "failpoints")]
    if crate::failpoint::hit("export.no_hard_link") {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    std::fs::hard_link(from, to)
}

fn remove_tmp(tmp: &Path) {
    let _ = std::fs::remove_file(tmp);
    // render's own temp file: `<tmp with its extension replaced>.jpg.tmp`, so it carries the run id too
    let _ = std::fs::remove_file(tmp.with_extension("jpg.tmp"));
}

fn new_run_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut h = blake3::Hasher::new();
    h.update(&nanos.to_le_bytes());
    h.update(&std::process::id().to_le_bytes());
    h.update(&N.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    h.finalize()
        .to_hex()
        .as_str()
        .get(..8)
        .unwrap_or_default()
        .to_string()
}

/// Rows left in `writing` under `dest` (S08 §2 item 11). A complete target becomes `done`; an old file
/// recorded as `prev` is given back its `done` row (edit hash NULL: it shows as changed); anything else
/// loses its row. Only recorded temp names that match the run pattern are removed.
fn repair(lib: &Library, dest: &Path) -> Result<(), ExportError> {
    for r in lib.export_rows()? {
        if r.meta.state != ExportRowState::Writing || r.path.parent() != Some(dest) {
            continue;
        }
        let (tmp, prev) = match r.meta.tmp.as_deref() {
            Some(t) => {
                let (t, p) = split_tmp(t);
                (Some(PathBuf::from(t)), p.map(str::to_string))
            }
            None => (None, None),
        };
        let now_hash = r
            .path
            .is_file()
            .then(|| shoot::hash_file(&r.path).ok())
            .flatten();
        let whole = !r.meta.file_hash.is_empty() && now_hash.as_deref() == Some(&r.meta.file_hash);
        if let (Some(eh), true) = (&r.edit_hash, whole) {
            let meta = ExportMeta {
                state: ExportRowState::Done,
                tmp: None,
                ..r.meta.clone()
            };
            lib.record_export(&r.hash, &r.path, eh, meta)?;
        } else if let Some(old) = prev.filter(|p| now_hash.as_deref() == Some(p.as_str())) {
            let meta = ExportMeta {
                state: ExportRowState::Done,
                tmp: None,
                file_hash: old,
                width: 0,
                height: 0,
                bytes: std::fs::metadata(&r.path).map_or(0, |m| m.len()),
                ..r.meta.clone()
            };
            lib.record_export(&r.hash, &r.path, "", meta)?;
        } else {
            lib.delete_export(&r.hash, &r.path)?;
        }
        if let Some(t) = tmp.filter(|t| is_run_tmp(t, dest)) {
            remove_tmp(&t);
        }
    }
    Ok(())
}

type RenderFn<'a> = &'a dyn Fn(&Path, &Path) -> Result<(u32, u32), String>;

/// Serial; cancel is checked between photos. The photo in flight finishes.
pub fn run(
    lib: &Library,
    plan: &ExportPlan,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    run_inner(lib, plan, progress, cancel, None)
}

/// `run` with the render replaced by `render(source, out) -> (width, height)` or an error code (tests).
#[doc(hidden)]
pub fn run_with(
    lib: &Library,
    plan: &ExportPlan,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
    render: RenderFn,
) -> Result<ExportReport, ExportError> {
    run_inner(lib, plan, progress, cancel, Some(render))
}

fn run_inner(
    lib: &Library,
    plan: &ExportPlan,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
    render: Option<RenderFn>,
) -> Result<ExportReport, ExportError> {
    let dest = &plan.settings.dest;
    check_dest(dest)?;
    repair(lib, dest)?;
    let run_id = new_run_id();
    let names: HashSet<String> = plan
        .items
        .iter()
        .map(|i| lower_file_name(&i.target_path))
        .collect();
    let total = plan.items.len() as u64;
    let mut rep = ExportReport::default();
    for (i, item) in plan.items.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            break;
        }
        failpoint!("export.before_render");
        match run_one(lib, &plan.settings, item, &names, &run_id, render) {
            // S08 §2 item 12: already done with this edit and these settings: nothing is written
            Ok(false) => {}
            Ok(true) => rep.written.push(item.hash.clone()),
            Err(Fail::Photo(code)) => rep.failed.push((item.hash.clone(), code)),
            Err(Fail::Stop(code)) => {
                rep.stopped = Some(code);
                break;
            }
            Err(Fail::Lib(e)) => return Err(e.into()),
        }
        progress(Progress {
            done: i as u64 + 1,
            total,
            current: item.target_path.file_name().map(PathBuf::from),
        });
    }
    Ok(rep)
}

/// The row of a done export at `path`, as it was read at the start of the photo.
fn done_row<'a>(rows: &'a [ExportRow], hash: &str, path: &Path) -> Option<&'a ExportRow> {
    rows.iter().find(|r| {
        r.hash == hash
            && r.path == path
            && r.meta.state == ExportRowState::Done
            && !r.meta.file_hash.is_empty()
    })
}

/// Gives `path` the row it had before this photo's `writing` row replaced it, or none.
fn restore_row(lib: &Library, hash: &str, path: &Path, prev: Option<&ExportRow>) {
    let _ = match prev {
        Some(p) => lib.record_export(
            &p.hash,
            &p.path,
            p.edit_hash.as_deref().unwrap_or_default(),
            p.meta.clone(),
        ),
        None => lib.delete_export(hash, path),
    };
}

/// `Ok(true)` = written, `Ok(false)` = already done and unchanged.
fn run_one(
    lib: &Library,
    s: &ExportSettings,
    item: &PlanItem,
    plan_names: &HashSet<String>,
    run_id: &str,
    render: Option<RenderFn>,
) -> Result<bool, Fail> {
    let dest = s.dest.as_path();
    // The plan is not trusted: the target must be directly in `dest`, the source must be the library's.
    if item.target_path.parent() != Some(dest) {
        return Err(plan_fail());
    }
    let st = lib.state(&item.hash).map_err(lib_fail)?;
    let doc = match st.document {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return Err(Fail::Photo("E_DOC_NEWER".to_string())),
        StateDoc::Unreadable { .. } => return Err(Fail::Photo("E_DOC_PARSE".to_string())),
    };
    // Rendered from this one value and recorded with its hash, even when it changed since the plan.
    let edit_hash = lib
        .edit_hash_of(&doc)
        .ok_or_else(|| Fail::Photo("E_PRESET_MISSING".to_string()))?;
    let (look, v1doc) = edit::to_v1(&doc).map_err(|e| Fail::Photo(e.code().to_string()))?;
    let Some(source) = st.paths.iter().find(|p| p.is_file()) else {
        return Err(Fail::Photo(ExportError::Offline.code().to_string()));
    };
    if *source != item.source_path {
        return Err(plan_fail());
    }
    let rows = lib.export_rows().map_err(lib_fail)?;
    let mut target = item.target_path.clone();
    if let Some(p) = done_row(&rows, &item.hash, &target) {
        let m = &p.meta;
        let same = p.edit_hash.as_deref() == Some(edit_hash.as_str())
            && m.format == s.format
            && m.quality == s.quality
            && m.metadata == s.metadata
            && m.enlarge.is_none()
            && m.format_v == 1
            && std::fs::metadata(&target).is_ok_and(|f| f.len() == m.bytes)
            && shoot::hash_file(&target).is_ok_and(|h| h == m.file_hash);
        if same {
            return Ok(false);
        }
    }
    // `<target>.<run id>.rawflow-tmp`; a file already at that name is never reused or overwritten.
    let mut tmp_name = target.clone().into_os_string();
    tmp_name.push(format!(".{run_id}.rawflow-tmp"));
    let tmp = PathBuf::from(tmp_name);
    if tmp.symlink_metadata().is_ok() || tmp.with_extension("jpg.tmp").symlink_metadata().is_ok() {
        return Err(Fail::Photo(
            ExportError::Dest {
                dest: String::new(),
            }
            .code()
            .to_string(),
        ));
    }
    let seed = u64::from_str_radix(item.hash.get(..16).unwrap_or("0"), 16).unwrap_or(0);
    let max = match s.resize {
        Resize::Original => None,
        Resize::LongEdge(n) => Some(n),
    };
    let rendered = match render {
        Some(f) => f(&item.source_path, &tmp).map_err(code_fail),
        None => render::render(&item.source_path, &look, &v1doc, &tmp, max, seed)
            .map(|i| (i.width, i.height))
            .map_err(|e| render_fail(e.as_ref())),
    };
    let (width, height) = match rendered {
        Ok(wh) => wh,
        Err(f) => {
            remove_tmp(&tmp);
            return Err(f);
        }
    };
    let sized = std::fs::File::open(&tmp)
        .and_then(|f| f.sync_all())
        .and_then(|()| std::fs::metadata(&tmp))
        .and_then(|m| shoot::hash_file(&tmp).map(|h| (m.len(), h)));
    let (bytes, file_hash) = match sized {
        Ok(x) => x,
        Err(e) => {
            remove_tmp(&tmp);
            return Err(io_fail(&e, "E_RENDER_IO"));
        }
    };
    let mut meta = ExportMeta {
        format: s.format,
        width,
        height,
        quality: s.quality,
        bytes,
        metadata: s.metadata,
        enlarge: None,
        format_v: 1,
        file_hash,
        state: ExportRowState::Writing,
        tmp: None,
    };
    let prev_of = |t: &Path| done_row(&rows, &item.hash, t).cloned();
    let mut prev = prev_of(&target);
    meta.tmp = Some(tmp_field(
        &tmp,
        prev.as_ref().map(|p| p.meta.file_hash.as_str()),
    ));
    if let Err(e) = lib.record_export(&item.hash, &target, &edit_hash, meta.clone()) {
        remove_tmp(&tmp);
        return Err(rec_fail(e));
    }
    failpoint!(
        "export.after_tmp",
        Fail::Photo("E_EXPORT_FAILPOINT".to_string())
    );
    // The target again, immediately before the rename: our own unchanged file is replaced; anything else
    // (a foreign file, or ours changed by the user since) is kept and this photo goes to the next free name.
    let base = target
        .file_stem()
        .map(|b| b.to_string_lossy().into_owned())
        .unwrap_or_default();
    for _ in 0..50 {
        let exists = target.symlink_metadata().is_ok();
        let ours = exists
            && prev
                .as_ref()
                .is_some_and(|p| shoot::hash_file(&target).is_ok_and(|h| h == p.meta.file_hash));
        if exists && !ours {
            let (new, _) = pick_target(
                dest,
                &base,
                s.format.ext(),
                &item.hash,
                &rows,
                &lower_names(dest),
                plan_names,
            );
            let new_prev = prev_of(&new);
            meta.tmp = Some(tmp_field(
                &tmp,
                new_prev.as_ref().map(|p| p.meta.file_hash.as_str()),
            ));
            if let Err(e) = lib.record_export(&item.hash, &new, &edit_hash, meta.clone()) {
                restore_row(lib, &item.hash, &target, prev.as_ref());
                remove_tmp(&tmp);
                return Err(rec_fail(e));
            }
            restore_row(lib, &item.hash, &target, prev.as_ref());
            target = new;
            prev = new_prev;
            continue;
        }
        // ponytail: replacing our own unchanged file has a small window in which a user save over it is lost;
        // closing it needs `renamex_np(RENAME_EXCL)`-style calls (libc), not a dependency.
        let placed = if exists {
            std::fs::rename(&tmp, &target)
        } else {
            failpoint!("export.before_link");
            // no-clobber: a file that appears now makes `hard_link` fail and the loop pick another name
            match hard_link(&tmp, &target) {
                Ok(()) => {
                    if let Err(e) = std::fs::remove_file(&tmp) {
                        // The photo is placed but its temp twin is not gone: keep the `writing` row (it names the
                        // temp) so the next run's repair marks it done and removes the temp.
                        return Err(io_fail(&e, "E_EXPORT_DEST"));
                    }
                    Ok(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                // No hard links here (exFAT, FAT, some network shares): claim the name with an exclusive create,
                // then rename over our own placeholder. A file already there fails the claim and gets a new name;
                // anything appearing after the claim had to replace our placeholder, never the other way round.
                Err(_) => match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                {
                    Ok(_) => std::fs::rename(&tmp, &target).inspect_err(|_| {
                        // remove the placeholder only while it is still our empty file
                        if target.metadata().is_ok_and(|m| m.len() == 0) {
                            let _ = std::fs::remove_file(&target);
                        }
                    }),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => Err(e),
                },
            }
        };
        if let Err(e) = placed {
            remove_tmp(&tmp);
            restore_row(lib, &item.hash, &target, prev.as_ref());
            return Err(io_fail(&e, "E_EXPORT_DEST"));
        }
        // ponytail: plain fsync of the directory; macOS F_FULLFSYNC needs libc, which is not a dependency.
        let _ = std::fs::File::open(dest).and_then(|d| d.sync_all());
        failpoint!(
            "export.after_rename",
            Fail::Photo("E_EXPORT_FAILPOINT".to_string())
        );
        meta.state = ExportRowState::Done;
        meta.tmp = None;
        // A failure here leaves the `writing` row and the file in place; the next run repairs the row.
        return lib
            .record_export(&item.hash, &target, &edit_hash, meta)
            .map(|()| true)
            .map_err(rec_fail);
    }
    remove_tmp(&tmp);
    restore_row(lib, &item.hash, &target, prev.as_ref());
    Err(Fail::Photo(
        ExportError::Dest {
            dest: String::new(),
        }
        .code()
        .to_string(),
    ))
}
