// SPDX-License-Identifier: GPL-3.0-or-later
//! Export (S08): `plan` writes nothing, `run` renders `jobs` photos at once to JPEG, 16-bit TIFF or 16-bit
//! PNG with the CPU pipeline (S02), and never replaces a file it did not write.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{self, EditDoc, EditError};
use crate::failpoint;
use crate::geometry;
use crate::library::{
    iso_utc, kind_of, ExportMeta, ExportRow, ExportRowState, FileKind, FileState, FileStep,
    ItemKey, Library, Meta, OnFile, PhotoInfo, PhotoVersion, Progress, StateDoc,
};
use crate::local::Skip;
use crate::render::{self, Frame32, Look, RenderError};
use crate::{exif, models, shoot};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;

mod presets;
mod sample;
pub(crate) use presets::valid_own_presets;
pub use presets::{
    export_presets, preset_remove, preset_save, preset_settings, preset_use, ExportPreset,
    ExportPresets,
};
pub use sample::{sample, ExportSample, SampleCache, SamplePicture};

/// The sRGB profile every export embeds (S08 §2 item 2; CC0, see `assets/README.md`).
const SRGB_ICC: &[u8] = include_bytes!("../assets/sRGB-v2-magic.icc");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MetadataMode {
    All,
    #[default]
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Resize {
    #[default]
    Original,
    LongEdge(u32),
}

/// S12 owns the rules; until Phase 7 only `None` is accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Pending,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
    /// Also write a file for each version of a photo that is not the open one (§2 item 21).
    pub every_version: bool,
}

/// `min(4, max(1, cores / 2))` (S08 §2 item 18).
#[doc(hidden)]
pub fn default_jobs(cores: usize) -> u8 {
    (cores / 2).clamp(1, 4) as u8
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
            metadata: MetadataMode::NoGps,
            scope: Scope::Pending,
            jobs: default_jobs(cores),
            every_version: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Action {
    Write,
    Overwrite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlanItem {
    pub hash: String,
    pub source_path: PathBuf,
    pub target_path: PathBuf,
    pub action: Action,
    pub edit_hash: String,
    /// The slot of the version to render; absent = the open one, the photo's own export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportPlan {
    pub settings: ExportSettings,
    pub items: Vec<PlanItem>,
    pub skipped: Vec<(ItemKey, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

pub(crate) fn validate_settings(s: &ExportSettings) -> Result<(), ExportError> {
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
    // S12 owns `enlarge` (Phase 7).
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
pub(crate) fn fill_name(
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

/// The canonicalised folder, or the folder as given when it cannot be resolved.
fn canon_dir(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// Every `paths` row of the library by lower-cased file name: the originals an export target could replace.
struct Originals(HashMap<String, Vec<PathBuf>>);

impl Originals {
    fn load(lib: &Library) -> Result<Self, EditError> {
        let mut m: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for p in lib.all_paths()? {
            m.entry(lower_file_name(&p)).or_default().push(p);
        }
        Ok(Self(m))
    }

    /// Is `<dest>/<file>` the canonical path of a known original?
    fn has(&self, dest_canon: &Path, file: &str) -> bool {
        self.0
            .get(&file.to_lowercase())
            .is_some_and(|named| names_target(named, dest_canon, file))
    }
}

/// Does one of `named` (paths with the file name of `file`) canonicalise to `<dest_canon>/<file>`? The
/// canonicalised folder plus the file name, lower-cased, on both sides (S08 §2 item 6).
fn names_target(named: &[PathBuf], dest_canon: &Path, file: &str) -> bool {
    let key = |dir: &Path, name: &str| dir.join(name).to_string_lossy().to_lowercase();
    let want = key(dest_canon, file);
    named.iter().any(|p| {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
        let dir = p.parent().map(canon_dir);
        matches!((dir, name), (Some(d), Some(n)) if key(&d, &n) == want)
    })
}

/// `names_target` against a fresh query of the library for that one name (`run`: an original may have been
/// added since the plan).
fn original_named(lib: &Library, dest_canon: &Path, file: &str) -> Result<bool, EditError> {
    Ok(names_target(&lib.paths_named(file)?, dest_canon, file))
}

/// A file this photo exported before and nobody changed since (`rows` are the photo's). `plan` looks at the
/// size and the modification time only (`full` false: no file is read); `run` compares the BLAKE3 of the file
/// with the row's `file_hash`. A `writing` row counts too, for a crashed run that the next `run` will repair:
/// its target is ours when it holds the new file (renamed, not yet `done`) or the previous file recorded in
/// the row's `tmp` (`prev=`); that rare case is always hashed.
fn is_ours(path: &Path, rows: &[ExportRow], full: bool) -> bool {
    let Ok(m) = std::fs::metadata(path) else {
        return false;
    };
    if !m.is_file() {
        return false;
    }
    let mine = |r: &&ExportRow| r.path == path && !r.meta.file_hash.is_empty();
    let hash = std::cell::OnceCell::new();
    let now = || hash.get_or_init(|| shoot::hash_file(path).ok()).clone();
    rows.iter().filter(mine).any(|r| match r.meta.state {
        ExportRowState::Done if !full => {
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| iso_utc(d.as_secs() as i64));
            m.len() == r.meta.bytes && modified.is_some_and(|t| t <= r.exported_at)
        }
        ExportRowState::Done => now().is_some_and(|h| r.meta.file_hash == h),
        ExportRowState::Writing => now().is_some_and(|h| {
            r.meta.file_hash == h
                || r.meta
                    .tmp
                    .as_deref()
                    .and_then(|t| split_tmp(t).1)
                    .is_some_and(|p| p == h)
        }),
    })
}

/// First free `<base>.<ext>`, `<base>-2.<ext>`, …; names compare lower-cased. Our own unchanged file is
/// reused. A candidate that is the path of a known original refuses the photo (`E_EXPORT_WOULD_OVERWRITE`).
#[allow(clippy::too_many_arguments)] // one plan call site and one run call site
fn pick_target(
    is_original: &dyn Fn(&str) -> Result<bool, EditError>,
    dest: &Path,
    base: &str,
    ext: &str,
    rows: &[ExportRow],
    full: bool,
    existing: &HashSet<String>,
    used: &HashSet<String>,
) -> Result<(PathBuf, Action), ExportError> {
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
        if is_original(&file)? {
            return Err(ExportError::WouldOverwrite {
                path: path.to_string_lossy().into_owned(),
            });
        }
        if used.contains(&lname) {
            continue;
        }
        if !existing.contains(&lname) {
            return Ok((path, Action::Write));
        }
        if is_ours(&path, rows, full) {
            return Ok((path, Action::Overwrite));
        }
    }
}

enum Outcome {
    Item(Box<PlanItem>),
    Skip(String),
    /// Already exported, to this file.
    Drop(PathBuf),
}

fn is_library_failure(e: &EditError) -> bool {
    matches!(e, EditError::LibraryIo { .. } | EditError::LibraryBusy)
}

/// The settings that make a `done` row "the same output" (S08 §2 items 8 and 12), the size aside: the edit
/// hash, `format`, `quality` and `metadata` (both only for JPEG: 16-bit files ignore them), `enlarge`, `format_v`.
fn same_output(r: &ExportRow, edit_hash: &str, s: &ExportSettings) -> bool {
    let m = &r.meta;
    r.edit_hash.as_deref() == Some(edit_hash)
        && m.state == ExportRowState::Done
        && m.format == s.format
        && (s.format != ExportFormat::Jpeg || (m.quality == s.quality && m.metadata == s.metadata))
        && m.enlarge.is_none()
        && m.format_v == 1
        && !m.file_hash.is_empty()
}

/// Size `Resize::LongEdge(n)` gives a frame of `w`×`h`: the short edge is `round(short × n / long)`, at
/// least 1; a long edge of `n` or less is unchanged (S08 §2 item 3).
fn resized(w: usize, h: usize, resize: Resize) -> (usize, usize) {
    match resize {
        Resize::LongEdge(n) if w.max(h) > n as usize => {
            let ratio = (f64::from(n) / w as f64).min(f64::from(n) / h as f64);
            (
                ((w as f64 * ratio).round() as usize).max(1),
                ((h as f64 * ratio).round() as usize).max(1),
            )
        }
        _ => (w, h),
    }
}

/// The size of the photo as `doc` crops and turns it, before any resize; `None` when the library has no size for it.
fn full_size(lib: &Library, hash: &str, doc: &EditDoc) -> Option<(usize, usize)> {
    let (w, h, orientation) = lib.photo_size(hash).ok().flatten()?;
    let (look, _) = edit::to_v1(doc).ok()?;
    let g = edit::resolve(&look.preset, doc).geometry;
    let full = (w as usize, h as usize);
    Some(geometry::output_size(&g, orientation, full))
}

/// Does the written size of `r` equal what `s` would produce for this photo now? The size of the decoded
/// original comes from `photo_meta`; for a RAW that is the sensor size, so a RAW matches within 2 % (at least
/// 64 px). An unknown size matches (nothing to compare).
fn size_ok(
    lib: &Library,
    hash: &str,
    doc: &EditDoc,
    s: &ExportSettings,
    r: &ExportRow,
    raw: bool,
) -> bool {
    if r.meta.width == 0 || r.meta.height == 0 {
        return true;
    }
    let Some((gw, gh)) = full_size(lib, hash, doc) else {
        return true;
    };
    let (ew, eh) = resized(gw, gh, s.resize);
    // the long edge is exactly `n` when a resize shrank the photo
    let shrunk_to = match s.resize {
        Resize::LongEdge(n) if gw.max(gh) > n as usize => Some(n as usize),
        _ => None,
    };
    size_matches((r.meta.width, r.meta.height), (ew, eh), shrunk_to, raw)
}

/// Is the written size `row` the expected `exp`? Exact, except that a RAW's expected size comes from the
/// sensor size and is matched within 2 % (at least 64 px) when the settings keep the original size; when a
/// resize shrank the photo to `shrunk_to`, the long edge is exact and only the short edge has the tolerance.
fn size_matches(row: (u32, u32), exp: (usize, usize), shrunk_to: Option<usize>, raw: bool) -> bool {
    let near = |a: usize, b: usize| {
        if raw {
            a.abs_diff(b) <= (b / 50).max(64)
        } else {
            a == b
        }
    };
    let (rw, rh) = (row.0 as usize, row.1 as usize);
    match shrunk_to {
        Some(n) => rw.max(rh) == n && near(rw.min(rh), exp.0.min(exp.1)),
        None => near(rw, exp.0) && near(rh, exp.1),
    }
}

/// Writes nothing. Per-photo problems go to `skipped`; a library failure fails the plan.
pub fn plan(
    lib: &Library,
    keys: &[ItemKey],
    s: &ExportSettings,
) -> Result<ExportPlan, ExportError> {
    plan_inner(lib, keys, s, false)
}

/// `plan` for a preview (`rawflow export --plan`): a `dest` that does not exist yet is not an
/// error, because `prepare_dest(dest, true)` would create it before the run.
pub fn plan_preview(
    lib: &Library,
    keys: &[ItemKey],
    s: &ExportSettings,
) -> Result<ExportPlan, ExportError> {
    plan_inner(lib, keys, s, true)
}

/// v1 made the folder it exported to. `create`: make it (and its parents) when it is missing;
/// otherwise only look. `Ok(true)` = the folder was missing (made, or to be made); a folder that
/// exists must be a writable one, else `E_EXPORT_DEST`, as an empty path is.
pub fn prepare_dest(dest: &Path, create: bool) -> Result<bool, ExportError> {
    if dest.as_os_str().is_empty() {
        return check_dest(dest).map(|()| false);
    }
    if std::fs::symlink_metadata(dest).is_ok() {
        return check_dest(dest).map(|()| false);
    }
    if create {
        std::fs::create_dir_all(dest).map_err(|_| ExportError::Dest {
            dest: dest.to_string_lossy().into_owned(),
        })?;
        check_dest(dest)?;
    }
    Ok(true)
}

fn plan_inner(
    lib: &Library,
    keys: &[ItemKey],
    s: &ExportSettings,
    missing_dest_ok: bool,
) -> Result<ExportPlan, ExportError> {
    validate_settings(s)?;
    fill_name(&s.name, "x", 1, "2000-01-01", "none")?;
    if !(missing_dest_ok && !s.dest.as_os_str().is_empty() && !s.dest.exists()) {
        check_dest(&s.dest)?;
    }
    // Targets and rows hold the canonical folder, so `dest` given as `./d`, `d/../d` or a symlink is one place.
    let dest_canon = canon_dir(&s.dest);
    let mut by_hash: HashMap<String, Vec<ExportRow>> = HashMap::new();
    for r in lib.export_rows()? {
        by_hash.entry(r.hash.clone()).or_default().push(r);
    }
    let originals = Originals::load(lib)?;
    let fps = crate::presets::fingerprints();
    let existing = lower_names(&dest_canon);
    let mut used = HashSet::new();
    let mut seen = HashSet::new();
    let mut seq = 1;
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
        let ctx = Ctx {
            lib,
            s,
            by_hash: &by_hash,
            fps: &fps,
            originals: &originals,
            existing: &existing,
            dest_canon: &dest_canon,
            seq,
        };
        let own = match plan_one(&ctx, &used, &hash)? {
            Outcome::Item(item) => {
                used.insert(lower_file_name(&item.target_path));
                let target = item.target_path.clone();
                out.items.push(*item);
                seq += 1;
                target
            }
            Outcome::Skip(code) => {
                out.skipped.push((key.clone(), code));
                continue;
            }
            Outcome::Drop(target) => target,
        };
        if !s.every_version {
            continue;
        }
        // First the files that stay as they are, so no other version is given one of them.
        let versions = lib.other_versions(&hash)?;
        for (v, doc) in &versions {
            if let Outcome::Drop(kept) = plan_version(&ctx, &used, &hash, &own, v, doc.clone())? {
                used.insert(lower_file_name(&kept));
            }
        }
        for (v, doc) in versions {
            match plan_version(&ctx, &used, &hash, &own, &v, doc)? {
                Outcome::Item(item) => {
                    used.insert(lower_file_name(&item.target_path));
                    out.items.push(*item);
                }
                Outcome::Skip(code) => out.skipped.push((key.clone(), code)),
                Outcome::Drop(_) => {}
            }
        }
    }
    Ok(out)
}

/// What `plan_one` reads from the plan in progress.
struct Ctx<'a> {
    lib: &'a Library,
    s: &'a ExportSettings,
    /// The `exports` rows by photo.
    by_hash: &'a HashMap<String, Vec<ExportRow>>,
    /// Preset fingerprints, read once for the plan.
    fps: &'a HashMap<String, String>,
    originals: &'a Originals,
    existing: &'a HashSet<String>,
    dest_canon: &'a Path,
    seq: usize,
}

/// The capture date `YYYY-MM-DD`: from the library, else read from the original, else the file's mtime
/// date. The mtime date is the UTC date, not the local one: the local time zone needs a tz source and std has
/// none (a new dependency was decided against). A file saved at 23:30 UTC is dated that UTC day.
fn date_of(lib: &Library, hash: &str, source: &Path) -> Result<String, EditError> {
    let day = |c: String| c.get(..10).map(str::to_string);
    if let Some(d) = lib.captured_at(hash)?.and_then(day) {
        return Ok(d);
    }
    if let Some(d) = exif::read(source)
        .ok()
        .and_then(|m| m.captured_at)
        .and_then(day)
    {
        return Ok(d);
    }
    Ok(std::fs::metadata(source)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| iso_utc(d.as_secs() as i64).get(..10).map(str::to_string))
        .unwrap_or_default())
}

/// The photo's own file: its open version.
fn plan_one(c: &Ctx, used: &HashSet<String>, hash: &str) -> Result<Outcome, ExportError> {
    let (lib, s) = (c.lib, c.s);
    let st = match lib.state(hash) {
        Ok(st) => st,
        Err(e) if is_library_failure(&e) => return Err(e.into()),
        Err(e) => return Ok(Outcome::Skip(e.code().to_string())),
    };
    let skip = |code: &str| Ok(Outcome::Skip(code.to_string()));
    let doc = match st.document.clone() {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return skip("E_DOC_NEWER"),
        StateDoc::Unreadable { .. } => return skip("E_DOC_PARSE"),
    };
    let Some(edit_hash) = crate::library::hash_doc(&doc, c.fps) else {
        return skip("E_PRESET_MISSING");
    };
    let rows: &[ExportRow] = c.by_hash.get(hash).map_or(&[], Vec::as_slice);
    // S08 §2 item 8: pending is per destination.
    let here = |r: &&ExportRow| {
        r.meta.state == ExportRowState::Done
            && r.path.parent() == Some(c.dest_canon)
            && r.meta.slot.is_none()
    };
    let raw = st
        .original()
        .is_some_and(|p| kind_of(p) == Some(FileKind::Raw));
    if s.scope == Scope::Pending {
        let current = rows
            .iter()
            .filter(here)
            .find(|r| same_output(r, &edit_hash, s) && size_ok(lib, hash, &doc, s, r, raw));
        if let Some(r) = current {
            return Ok(Outcome::Drop(r.path.clone()));
        }
    }
    if models::lacks_model(&doc, crate::subject::available()) {
        return skip(models::MISSING);
    }
    let Some(source) = st.original() else {
        return skip("E_EXPORT_OFFLINE");
    };
    if kind_of(source).is_none() {
        return skip("E_FORMAT_UNSUPPORTED");
    }
    // A photo that already has a done export of this format in `dest` goes to that same path, whatever the
    // template yields now, so `{seq}` or `{preset}` changing never leaves a twin.
    let again = rows
        .iter()
        .filter(here)
        .filter(|r| r.meta.format == s.format && r.meta.enlarge.is_none())
        .max_by(|a, b| a.exported_at.cmp(&b.exported_at));
    if let Some(r) = again {
        let file = lower_file_name(&r.path);
        if c.originals.has(c.dest_canon, &file) {
            return skip("E_EXPORT_WOULD_OVERWRITE");
        }
        let there = r.path.exists();
        let free = !used.contains(&file)
            && if there {
                is_ours(&r.path, rows, false)
            } else {
                !c.existing.contains(&file)
            };
        if free {
            let action = if there {
                Action::Overwrite
            } else {
                Action::Write
            };
            return Ok(Outcome::Item(Box::new(PlanItem {
                hash: hash.to_string(),
                source_path: source.clone(),
                target_path: r.path.clone(),
                action,
                edit_hash,
                version: None,
            })));
        }
    }
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let date = if s.name.contains("{date}") {
        date_of(lib, hash, source)?
    } else {
        String::new()
    };
    let preset = doc
        .preset
        .as_deref()
        .map_or("none", |p| p.split('@').next().unwrap_or(p));
    // a name that is bad for this photo only (a long stem) skips this photo
    let base = match fill_name(&s.name, &stem, c.seq, &date, preset) {
        Ok(b) => b,
        Err(e) => return skip(e.code()),
    };
    match pick_target(
        &|f| Ok(c.originals.has(c.dest_canon, f)),
        c.dest_canon,
        &base,
        s.format.ext(),
        rows,
        false,
        c.existing,
        used,
    ) {
        Ok((target_path, action)) => Ok(Outcome::Item(Box::new(PlanItem {
            hash: hash.to_string(),
            source_path: source.clone(),
            target_path,
            action,
            edit_hash,
            version: None,
        }))),
        Err(ExportError::Library(e)) => Err(e.into()),
        Err(e) => skip(e.code()),
    }
}

/// `<stem of the photo's own file> <version name>`, with the characters a file system refuses replaced.
fn version_base(own: &Path, name: &str) -> String {
    let stem = own
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
    format!("{stem} {name}")
}

/// The file of a version that is not open (§2 item 21), named after the photo's own file `own`.
fn plan_version(
    c: &Ctx,
    used: &HashSet<String>,
    hash: &str,
    own: &Path,
    v: &PhotoVersion,
    doc: StateDoc,
) -> Result<Outcome, ExportError> {
    let (lib, s) = (c.lib, c.s);
    let skip = |code: &str| Ok(Outcome::Skip(code.to_string()));
    let doc = match doc {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return skip("E_DOC_NEWER"),
        StateDoc::Unreadable { .. } => return skip("E_DOC_PARSE"),
    };
    let Some(edit_hash) = crate::library::hash_doc(&doc, c.fps) else {
        return skip("E_PRESET_MISSING");
    };
    let base = version_base(own, &v.name);
    if base.len() > 200 {
        return skip("E_EXPORT_NAME");
    }
    let rows: &[ExportRow] = c.by_hash.get(hash).map_or(&[], Vec::as_slice);
    let st = lib.state(hash)?;
    let source = st.original();
    let raw = source.is_some_and(|p| kind_of(p) == Some(FileKind::Raw));
    // `<base>` or `<base>-<n>`, as `pick_target` names files
    let named = |p: &Path| {
        p.file_stem()
            .and_then(|f| f.to_str())
            .and_then(|f| f.strip_prefix(base.as_str()))
            .is_some_and(|rest| {
                rest.is_empty()
                    || rest
                        .strip_prefix('-')
                        .is_some_and(|n| n.parse::<u32>().is_ok())
            })
    };
    if s.scope == Scope::Pending {
        let current = rows.iter().find(|r| {
            r.meta.slot == Some(v.slot)
                && r.path.parent() == Some(c.dest_canon)
                && named(&r.path)
                && same_output(r, &edit_hash, s)
                && size_ok(lib, hash, &doc, s, r, raw)
        });
        if let Some(r) = current {
            return Ok(Outcome::Drop(r.path.clone()));
        }
    }
    if models::lacks_model(&doc, crate::subject::available()) {
        return skip(models::MISSING);
    }
    let Some(source) = source else {
        return skip("E_EXPORT_OFFLINE");
    };
    if kind_of(source).is_none() {
        return skip("E_FORMAT_UNSUPPORTED");
    }
    match pick_target(
        &|f| Ok(c.originals.has(c.dest_canon, f)),
        c.dest_canon,
        &base,
        s.format.ext(),
        rows,
        false,
        c.existing,
        used,
    ) {
        Ok((target_path, action)) => Ok(Outcome::Item(Box::new(PlanItem {
            hash: hash.to_string(),
            source_path: source.clone(),
            target_path,
            action,
            edit_hash,
            version: Some(v.slot),
        }))),
        Err(ExportError::Library(e)) => Err(e.into()),
        Err(e) => skip(e.code()),
    }
}

/// How one photo of a run ended badly.
enum Fail {
    /// This photo only, with its code.
    Photo(String),
    /// The run stops with this code (disk full, or the library failed while recording).
    Stop(String),
    /// The file is placed but its `done` row could not be recorded (S08 §2 item 15, A44): the photo is in
    /// `failed` with the library code and the run stops; the next run repairs the row.
    Record(String),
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

fn render_fail(r: &RenderError) -> Fail {
    match r {
        RenderError::Io(cause) if cause.contains("No space left") => {
            Fail::Stop("E_EXPORT_DISK_FULL".to_string())
        }
        _ => Fail::Photo(r.code().to_string()),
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

/// The OS lock on `<dest>/.rawflow-export.lock` that makes one run per destination (S08 §2 item 13).
/// The file is removed with the lock; a run that opened the old file after that notices (same file check)
/// and opens again.
pub struct DestLock {
    file: Option<std::fs::File>,
    path: PathBuf,
}

#[cfg(unix)]
fn same_file(f: &std::fs::File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (f.metadata(), std::fs::metadata(path)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_: &std::fs::File, path: &Path) -> bool {
    path.exists()
}

impl DestLock {
    fn take(dest: &Path) -> Result<Self, ExportError> {
        let path = dest.join(".rawflow-export.lock");
        let bad = || ExportError::Dest {
            dest: dest.to_string_lossy().into_owned(),
        };
        for _ in 0..8 {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(|_| bad())?;
            match file.try_lock() {
                Ok(()) => {}
                Err(std::fs::TryLockError::WouldBlock) => return Err(ExportError::Busy),
                // A file system without locks (some shares): go on unlocked.
                Err(std::fs::TryLockError::Error(e))
                    if e.kind() == std::io::ErrorKind::Unsupported =>
                {
                    return Ok(Self { file: None, path });
                }
                Err(std::fs::TryLockError::Error(_)) => return Err(bad()),
            }
            if same_file(&file, &path) {
                return Ok(Self {
                    file: Some(file),
                    path,
                });
            }
        }
        Err(ExportError::Busy)
    }
}

impl Drop for DestLock {
    fn drop(&mut self) {
        // Removed while the lock is still held; closing the file releases it.
        if self.file.as_ref().is_some_and(|f| same_file(f, &self.path)) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Rows left in `writing` under `dest` (S08 §2 item 11). A complete target becomes `done`; an old file
/// recorded as `prev` is given back its `done` row (edit hash NULL: it shows as changed); anything else
/// loses its row. A row whose edit hash `info_set` cleared becomes `done` without one. Only recorded temp names
/// that match the run pattern are removed.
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
        if whole {
            let meta = ExportMeta {
                state: ExportRowState::Done,
                tmp: None,
                ..r.meta.clone()
            };
            let eh = r.edit_hash.as_deref().unwrap_or_default();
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

/// Takes `dest`'s export lock before a run starts, so a busy destination is the caller's own error
/// (S09-A12: `export_run` answers `E_EXPORT_BUSY` with no job). Hand it to `run_locked`.
pub fn lock_dest(dest: &Path) -> Result<DestLock, ExportError> {
    check_dest(dest)?;
    DestLock::take(&canon_dir(dest))
}

/// `run` with the destination lock already taken by `lock_dest` for the plan's `dest` (`None`: `run` takes it).
pub fn run_locked(
    lib: &Library,
    plan: &ExportPlan,
    lock: Option<DestLock>,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    run_steps(lib, plan, lock, progress, &|_, _, _| {}, cancel)
}

/// `run_locked` that also says what became of each file, right after it was written or failed.
pub fn run_steps(
    lib: &Library,
    plan: &ExportPlan,
    lock: Option<DestLock>,
    progress: &dyn Fn(Progress),
    on_file: OnFile,
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    run_inner(lib, plan, progress, on_file, cancel, None, lock)
}

type RenderFn<'a> = &'a (dyn Fn(&Path, &Path) -> Result<(u32, u32), String> + Sync);

/// Renders `plan.settings.jobs` photos at once; cancel is checked before each photo starts and the photos
/// in flight finish. Results are recorded in plan order, so the report does not depend on `jobs`.
pub fn run(
    lib: &Library,
    plan: &ExportPlan,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    run_inner(lib, plan, progress, &|_, _, _| {}, cancel, None, None)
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
    run_inner(
        lib,
        plan,
        progress,
        &|_, _, _| {},
        cancel,
        Some(render),
        None,
    )
}

type Done = (usize, usize, Result<bool, Fail>);

/// What a photo's end means for its file; `None` for a full disk, which leaves the photo waiting (S08-A27). The
/// codes are those the report puts in `failed`.
fn file_step(item: &PlanItem, r: &Result<bool, Fail>) -> Option<FileStep> {
    let (state, reason) = match r {
        Ok(true) => (FileState::Written, None),
        Ok(false) => (FileState::Unchanged, None),
        Err(Fail::Stop(code)) if code == "E_EXPORT_DISK_FULL" => return None,
        Err(Fail::Photo(code) | Fail::Stop(code) | Fail::Record(code)) => {
            (FileState::Failed, Some(code.clone()))
        }
        Err(Fail::Lib(e)) => (FileState::Failed, Some(e.code().to_string())),
    };
    Some(FileStep {
        path: item.source_path.clone(),
        state,
        hash: Some(item.hash.clone()),
        version: item.version,
        reason,
    })
}

fn run_inner(
    lib: &Library,
    plan: &ExportPlan,
    progress: &dyn Fn(Progress),
    on_file: OnFile,
    cancel: &AtomicBool,
    render: Option<RenderFn>,
    lock: Option<DestLock>,
) -> Result<ExportReport, ExportError> {
    let s = &plan.settings;
    check_dest(&s.dest)?;
    // the canonical folder, as the plan's targets and the rows hold it
    let dest_canon = canon_dir(&s.dest);
    let _lock = match lock {
        Some(l) if l.path.parent() == Some(dest_canon.as_path()) => l,
        _ => DestLock::take(&dest_canon)?,
    };
    // preset fingerprints are read once for the run: a preset edited after this point is the next run's
    let fps = crate::presets::fingerprints();
    repair(lib, &dest_canon)?;
    // For the whole run: the model may be asked for removal while it goes on.
    let people = models::hold_people(lib, plan);
    let run_id = new_run_id();
    let names: HashSet<String> = plan
        .items
        .iter()
        .map(|i| lower_file_name(&i.target_path))
        .collect();
    let total = plan.items.len();
    let jobs = usize::from(s.jobs.clamp(1, 8)).min(total.max(1));
    let next = AtomicUsize::new(0);
    // A stop code or a library failure: no photo starts after it.
    let halt = AtomicBool::new(false);
    let cancelled = AtomicBool::new(false);
    let work = |worker: usize, tx: mpsc::Sender<Done>, ack: mpsc::Receiver<()>| loop {
        if halt.load(Ordering::SeqCst) {
            break;
        }
        if cancel.load(Ordering::SeqCst) {
            if next.load(Ordering::SeqCst) < total {
                cancelled.store(true, Ordering::SeqCst);
            }
            break;
        }
        let i = next.fetch_add(1, Ordering::SeqCst);
        let Some(item) = plan.items.get(i) else { break };
        let r = run_one(
            lib,
            s,
            item,
            &names,
            &run_id,
            &dest_canon,
            &fps,
            people.is_some(),
            render,
        );
        if tx.send((worker, i, r)).is_err() {
            break;
        }
        // The next photo starts after `progress` has seen this one (so a cancel set there is in time).
        if ack.recv().is_err() {
            break;
        }
    };
    let work = &work;
    let mut slots: Vec<Option<Result<bool, Fail>>> = (0..total).map(|_| None).collect();
    std::thread::scope(|sc| {
        let (tx, rx) = mpsc::channel::<Done>();
        let mut acks = Vec::new();
        for w in 0..jobs {
            let (atx, arx) = mpsc::channel();
            acks.push(atx);
            let tx = tx.clone();
            sc.spawn(move || work(w, tx, arx));
        }
        drop(tx);
        for (n, (w, i, r)) in rx.into_iter().enumerate() {
            let done = n as u64 + 1;
            if matches!(r, Err(Fail::Stop(_) | Fail::Record(_) | Fail::Lib(_))) {
                halt.store(true, Ordering::SeqCst);
            }
            if let Some(step) = plan.items.get(i).and_then(|it| file_step(it, &r)) {
                on_file(step, done, total as u64);
            }
            if let Some(slot) = slots.get_mut(i) {
                *slot = Some(r);
            }
            progress(Progress {
                done,
                total: total as u64,
                current: plan
                    .items
                    .get(i)
                    .and_then(|it| it.target_path.file_name().map(PathBuf::from)),
            });
            if let Some(a) = acks.get(w) {
                let _ = a.send(());
            }
        }
    });
    let mut rep = ExportReport {
        cancelled: cancelled.load(Ordering::SeqCst),
        ..ExportReport::default()
    };
    for (item, slot) in plan.items.iter().zip(slots) {
        match slot {
            // S08 §2 item 12: already done with this edit and these settings: nothing is written
            None | Some(Ok(false)) => {}
            Some(Ok(true)) => rep.written.push(item.hash.clone()),
            Some(Err(Fail::Photo(code))) => rep.failed.push((item.hash.clone(), code)),
            // A photo that ends the run is in `failed` with its code too, except for a full disk (it is
            // still waiting, S08-A27). A library failure is a stop, not an `Err`: the files already written
            // stay in the report.
            Some(Err(Fail::Stop(code) | Fail::Record(code))) => {
                if code != "E_EXPORT_DISK_FULL" {
                    rep.failed.push((item.hash.clone(), code.clone()));
                }
                rep.stopped.get_or_insert(code);
            }
            Some(Err(Fail::Lib(e))) => {
                let code = e.code().to_string();
                rep.failed.push((item.hash.clone(), code.clone()));
                rep.stopped.get_or_insert(code);
            }
        }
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

/// `record_export` for a file made while the photo's info was `info`: when the info has changed since and the
/// file carries it, the row is recorded as changed (""). Checked after the write, so an `info_set` at any moment
/// either clears the row itself or is seen here.
fn record_with_info(
    lib: &Library,
    hash: &str,
    path: &Path,
    edit_hash: &str,
    meta: ExportMeta,
    info: &PhotoInfo,
) -> Result<(), EditError> {
    let carries = meta.format == ExportFormat::Jpeg && meta.metadata != MetadataMode::None;
    lib.record_export(hash, path, edit_hash, meta.clone())?;
    if carries && !lib.info_get(hash).is_ok_and(|now| now == *info) {
        lib.record_export(hash, path, "", meta)?;
    }
    Ok(())
}

/// Gives `path` the row it had before this photo's `writing` row replaced it, or none. `info` was read before `prev`.
fn restore_row(lib: &Library, hash: &str, path: &Path, prev: Option<&ExportRow>, info: &PhotoInfo) {
    let _ = match prev {
        Some(p) => record_with_info(
            lib,
            &p.hash,
            &p.path,
            p.edit_hash.as_deref().unwrap_or_default(),
            p.meta.clone(),
            info,
        ),
        None => lib.delete_export(hash, path),
    };
}

/// 16-bit RGB samples as the `image` encoders take them: native-endian bytes of `quantize16`, written
/// straight from the floats so no `Vec<u16>` copy sits between them. The frame is dropped here.
fn bytes16(frame: Frame32) -> Vec<u8> {
    let mut out = Vec::with_capacity(frame.px.len() * 6);
    for c in frame.px.iter().flatten() {
        out.extend_from_slice(&render::to_u16(*c).to_ne_bytes());
    }
    out
}

fn enc<E>(_: E) -> RenderError {
    RenderError::Encode
}

fn encode_jpeg(
    img: &image::RgbImage,
    quality: u8,
    app1: Option<&[u8]>,
) -> Result<Vec<u8>, RenderError> {
    let (w, h) = match (u16::try_from(img.width()), u16::try_from(img.height())) {
        (Ok(a), Ok(b)) => (a, b),
        _ => return Err(RenderError::Encode),
    };
    let mut jpeg = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut jpeg, quality);
    e.add_icc_profile(SRGB_ICC).map_err(enc)?;
    e.encode(img, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(enc)?;
    match app1 {
        Some(a) => exif::insert_app1(&jpeg, a).ok_or(RenderError::Encode),
        None => Ok(jpeg),
    }
}

/// The file bytes of a float frame (S08 §2 item 2): `quantize8` and the JPEG encoder at `quality`, or
/// `quantize16` and the TIFF or PNG encoder at `Rgb16`; the sRGB profile is embedded in all three. `app1`
/// is the EXIF segment of a JPEG. The same frame gives the same bytes on every run. The frame is taken
/// by value and dropped once quantised, so the float frame and the encoder's copy never coexist with a
/// third buffer.
#[doc(hidden)]
pub fn encode_frame(
    frame: Frame32,
    format: ExportFormat,
    quality: u8,
    app1: Option<&[u8]>,
) -> Result<Vec<u8>, RenderError> {
    use image::ImageEncoder;
    let dims = |f: &Frame32| match (u32::try_from(f.w), u32::try_from(f.h)) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err(RenderError::Encode),
    };
    let (w, h) = dims(&frame)?;
    match format {
        ExportFormat::Jpeg => {
            let img = render::quantize8(&frame);
            drop(frame);
            encode_jpeg(&img, quality, app1)
        }
        ExportFormat::Tiff16 => {
            let bytes = bytes16(frame);
            let mut out = std::io::Cursor::new(Vec::new());
            let mut e = image::codecs::tiff::TiffEncoder::new(&mut out);
            e.set_icc_profile(SRGB_ICC.to_vec()).map_err(enc)?;
            e.write_image(&bytes, w, h, image::ExtendedColorType::Rgb16)
                .map_err(enc)?;
            Ok(out.into_inner())
        }
        ExportFormat::Png16 => {
            let bytes = bytes16(frame);
            let mut out = Vec::new();
            let mut e = image::codecs::png::PngEncoder::new(&mut out);
            e.set_icc_profile(SRGB_ICC.to_vec()).map_err(enc)?;
            e.write_image(&bytes, w, h, image::ExtendedColorType::Rgb16)
                .map_err(enc)?;
            Ok(out)
        }
    }
}

/// Stage 1–5 and the resize of `produce`. The caller holds a decode permit.
fn developed(
    source: &Path,
    look: &Look,
    doc: &EditDoc,
    resize: Resize,
    seed: u64,
) -> Result<Frame32, Fail> {
    let (frame, done) = render::frame(source, look, doc, seed).map_err(|e| render_fail(&e))?;
    // The model's file was there but gave no answer: as without it, no file may count as this photo's.
    if done.skipped_masks.iter().any(|m| m.why == Skip::NoModel) {
        return Err(Fail::Photo(models::MISSING.to_string()));
    }
    let t = render::timing::start();
    let frame = match resize {
        Resize::Original => frame,
        Resize::LongEdge(n) => {
            let full = (frame.w, frame.h);
            let mut small = geometry::resize(frame, n);
            if (small.w, small.h) != full {
                render::sharpen_shrunk(&mut small);
            }
            small
        }
    };
    render::timing::add("resize", t);
    Ok(frame)
}

/// The EXIF segment of a JPEG; `None` for the other formats, which carry none.
fn exif_block(source: &Path, s: &ExportSettings, info: &PhotoInfo) -> Option<Vec<u8>> {
    (s.format == ExportFormat::Jpeg).then(|| {
        // best effort: an original whose EXIF cannot be read gets a block without fields
        let meta = match s.metadata {
            MetadataMode::None => Meta::default(),
            _ => exif::read(source).unwrap_or_default(),
        };
        exif::app1_with(&meta, info, s.metadata)
    })
}

/// The look a document renders with; a preset that is installed but whose LUT file is gone is `E_LUT_MISSING`.
fn look_of(doc: &EditDoc) -> Result<Look, Fail> {
    let (look, _) = edit::to_v1(doc).map_err(|e| {
        let id = doc.preset.as_deref();
        if let Some(id) = id.map(|p| p.split('@').next().unwrap_or(p)) {
            if let Err(l) = crate::presets::check_lut(id) {
                return render_fail(&l);
            }
        }
        Fail::Photo(e.code().to_string())
    })?;
    Ok(look)
}

fn seed_of(hash: &str) -> u64 {
    u64::from_str_radix(hash.get(..16).unwrap_or("0"), 16).unwrap_or(0)
}

/// Stage 1–5, resize (then sharpen, when that shrank the photo), quantise, encode (EXIF for a JPEG); returns the
/// file bytes and their size.
fn produce(
    source: &Path,
    look: &Look,
    doc: &EditDoc,
    s: &ExportSettings,
    info: &PhotoInfo,
    seed: u64,
) -> Result<(Vec<u8>, u32, u32), Fail> {
    // Held through the encode, which keeps its own copies of the frame (S08 item 18): at most
    // `mem::limits().background` full-resolution renders exist at once, whatever `jobs` is.
    let _permit = crate::mem::acquire(crate::mem::Class::Background);
    let frame = developed(source, look, doc, s.resize, seed)?;
    let app1 = exif_block(source, s, info);
    // ponytail: "encode" here is quantise + encode + EXIF (v1's also held write and rename).
    let t = render::timing::start();
    let (w, h) = (frame.w as u32, frame.h as u32);
    let bytes = encode_frame(frame, s.format, s.quality, app1.as_deref());
    render::timing::add("encode", t);
    render::timing::flush(&source.file_name().unwrap_or_default().to_string_lossy());
    let bytes = bytes.map_err(|e| render_fail(&e))?;
    Ok((bytes, w, h))
}

/// `Ok(true)` = written, `Ok(false)` = already done and unchanged.
#[allow(clippy::too_many_arguments)] // one call site; a struct would only rename the list
fn run_one(
    lib: &Library,
    s: &ExportSettings,
    item: &PlanItem,
    plan_names: &HashSet<String>,
    run_id: &str,
    dest_canon: &Path,
    fps: &HashMap<String, String>,
    people: bool,
    render: Option<RenderFn>,
) -> Result<bool, Fail> {
    let dest = dest_canon;
    // The plan is not trusted: the target must be directly in `dest`, the source must be the library's.
    if item.target_path.parent() != Some(dest) {
        return Err(plan_fail());
    }
    let st = lib.state(&item.hash).map_err(lib_fail)?;
    let document = match item.version {
        None => st.document.clone(),
        // deleted, or opened since the plan: this file is no longer the one to write
        Some(slot) => lib
            .other_versions(&item.hash)
            .map_err(lib_fail)?
            .into_iter()
            .find(|(v, _)| v.slot == slot)
            .map(|(_, d)| d)
            .ok_or_else(plan_fail)?,
    };
    let doc = match document {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return Err(Fail::Photo("E_DOC_NEWER".to_string())),
        StateDoc::Unreadable { .. } => return Err(Fail::Photo("E_DOC_PARSE".to_string())),
    };
    // Hashed, rendered and recorded from this one value (S08 §2 item 9); a different hash than the plan's
    // means the photo changed since (item 14).
    let edit_hash = crate::library::hash_doc(&doc, fps)
        .ok_or_else(|| Fail::Photo("E_PRESET_MISSING".to_string()))?;
    if edit_hash != item.edit_hash {
        return Err(plan_fail());
    }
    // The model may have been removed since the plan.
    if models::lacks_model(&doc, people) {
        return Err(Fail::Photo(models::MISSING.to_string()));
    }
    failpoint!("export.after_hash");
    let look = look_of(&doc)?;
    let Some(source) = st.original() else {
        // a file is there, but changed since the photo was read (cut short, or another card's): never exported as it
        let changed = st.paths.iter().any(|p| p.is_file());
        let offline = ExportError::Offline.code();
        let code = if changed {
            "E_FILE_UNREADABLE"
        } else {
            offline
        };
        return Err(Fail::Photo(code.to_string()));
    };
    if *source != item.source_path {
        return Err(plan_fail());
    }
    // What the person wrote about the photo (S04 item 33). Read before the rows: a change in between is then seen
    // as one by `record_with_info`.
    let info = lib.info_get(&item.hash).map_err(lib_fail)?;
    let rows = lib.export_rows_for(&item.hash).map_err(lib_fail)?;
    let mut target = item.target_path.clone();
    if let Some(p) = done_row(&rows, &item.hash, &target) {
        let m = &p.meta;
        let same = m.slot == item.version
            && same_output(p, &edit_hash, s)
            && (render.is_some()
                || size_ok(
                    lib,
                    &item.hash,
                    &doc,
                    s,
                    p,
                    kind_of(source) == Some(FileKind::Raw),
                ))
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
    if tmp.symlink_metadata().is_ok() {
        return Err(Fail::Photo(
            ExportError::Dest {
                dest: String::new(),
            }
            .code()
            .to_string(),
        ));
    }
    let seed = seed_of(&item.hash);
    failpoint!("export.before_render");
    let rendered = match render {
        Some(f) => f(&item.source_path, &tmp).map_err(code_fail),
        None => {
            let (bytes, w, h) = produce(&item.source_path, &look, &doc, s, &info, seed)?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .and_then(|mut f| f.write_all(&bytes).and_then(|()| f.sync_all()))
                .map(|()| (w, h))
                .map_err(|e| io_fail(&e, "E_RENDER_IO"))
        }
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
        slot: item.version,
    };
    let prev_of = |t: &Path| done_row(&rows, &item.hash, t).cloned();
    let mut prev = prev_of(&target);
    meta.tmp = Some(tmp_field(
        &tmp,
        prev.as_ref().map(|p| p.meta.file_hash.as_str()),
    ));
    if let Err(e) = record_with_info(lib, &item.hash, &target, &edit_hash, meta.clone(), &info) {
        remove_tmp(&tmp);
        return Err(rec_fail(e));
    }
    failpoint!(
        "export.after_tmp",
        Fail::Photo("E_EXPORT_FAILPOINT".to_string())
    );
    // The target again, immediately before the rename: our own unchanged file is replaced; anything else
    // (a foreign file, or ours changed by the user since) is kept and this photo goes to the next free name.
    // A target that is the path of a known original (also one added since the plan) refuses the photo.
    let base = target
        .file_stem()
        .map(|b| b.to_string_lossy().into_owned())
        .unwrap_or_default();
    let refuse = |lib: &Library, target: &Path, prev: Option<&ExportRow>, code: Fail| {
        remove_tmp(&tmp);
        restore_row(lib, &item.hash, target, prev, &info);
        Err(code)
    };
    for _ in 0..50 {
        let file = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // asked again each time, for this name only: an original may have been added since the plan
        match original_named(lib, dest_canon, &file) {
            Ok(false) => {}
            Ok(true) => {
                let code = ExportError::WouldOverwrite {
                    path: String::new(),
                }
                .code();
                return refuse(lib, &target, prev.as_ref(), Fail::Photo(code.to_string()));
            }
            Err(e) => return refuse(lib, &target, prev.as_ref(), lib_fail(e)),
        }
        let exists = target.symlink_metadata().is_ok();
        let ours = exists
            && prev
                .as_ref()
                .is_some_and(|p| shoot::hash_file(&target).is_ok_and(|h| h == p.meta.file_hash));
        if exists && !ours {
            let picked = pick_target(
                &|f| original_named(lib, dest_canon, f),
                dest,
                &base,
                s.format.ext(),
                &rows,
                true,
                &lower_names(dest),
                plan_names,
            );
            let new = match picked {
                Ok((new, _)) => new,
                Err(ExportError::Library(e)) => {
                    return refuse(lib, &target, prev.as_ref(), lib_fail(e));
                }
                Err(e) => {
                    return refuse(
                        lib,
                        &target,
                        prev.as_ref(),
                        Fail::Photo(e.code().to_string()),
                    );
                }
            };
            let new_prev = prev_of(&new);
            meta.tmp = Some(tmp_field(
                &tmp,
                new_prev.as_ref().map(|p| p.meta.file_hash.as_str()),
            ));
            if let Err(e) = record_with_info(lib, &item.hash, &new, &edit_hash, meta.clone(), &info)
            {
                restore_row(lib, &item.hash, &target, prev.as_ref(), &info);
                remove_tmp(&tmp);
                return Err(rec_fail(e));
            }
            restore_row(lib, &item.hash, &target, prev.as_ref(), &info);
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
            restore_row(lib, &item.hash, &target, prev.as_ref(), &info);
            return Err(io_fail(&e, "E_EXPORT_DEST"));
        }
        // `File::sync_all` already uses F_FULLFSYNC on macOS, so the file itself is durable; this fsync of the
        // directory is best effort (its error is ignored).
        let _ = std::fs::File::open(dest).and_then(|d| d.sync_all());
        failpoint!(
            "export.after_rename",
            Fail::Photo("E_EXPORT_FAILPOINT".to_string())
        );
        meta.state = ExportRowState::Done;
        meta.tmp = None;
        // A failure here leaves the `writing` row and the file in place; the next run repairs the row.
        return record_with_info(lib, &item.hash, &target, &edit_hash, meta, &info)
            .map(|()| true)
            .map_err(|e| {
                if is_library_failure(&e) {
                    Fail::Record(e.code().to_string())
                } else {
                    rec_fail(e)
                }
            });
    }
    remove_tmp(&tmp);
    restore_row(lib, &item.hash, &target, prev.as_ref(), &info);
    Err(Fail::Photo(
        ExportError::Dest {
            dest: String::new(),
        }
        .code()
        .to_string(),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_resize_to_another_long_edge_is_not_current_for_a_raw() {
        // exported at LongEdge 2000, the settings now say 2048: not current (the 2 % rule is not for this)
        assert!(!size_matches((2000, 1333), (2048, 1365), Some(2048), true));
        assert!(size_matches((2048, 1363), (2048, 1365), Some(2048), true));
        // the sensor size is only a hint for Original
        assert!(size_matches((6000, 4000), (6048, 4024), None, true));
        assert!(!size_matches((3000, 2000), (6048, 4024), None, true));
        // other files are exact
        assert!(!size_matches((2048, 1364), (2048, 1365), Some(2048), false));
    }
}
