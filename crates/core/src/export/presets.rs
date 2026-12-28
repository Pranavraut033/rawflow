// SPDX-License-Identifier: GPL-3.0-or-later
//! Export presets (S15 §5.2): a name for format, quality, size, location and folder. Which photos are exported, the
//! file names and the speed are no part of one. "Preset" alone means a look (S06).
use super::{
    setting, validate_settings, ExportError, ExportFormat, ExportRowState, ExportSettings,
    MetadataMode, Resize,
};
use crate::edit::EditError;
use crate::library::{is_bidi, Library, Setting};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The person's own presets, and the name of the one used last. Both stay on this computer: a folder is one of its own.
const OWN: &str = "export_presets";
const LAST: &str = "export_preset";
const MAX_OWN: usize = 50;
const MAX_NAME: usize = 40;
const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportPreset {
    pub name: String,
    /// Comes with rawflow and cannot be removed.
    pub built_in: bool,
    pub format: ExportFormat,
    pub quality: u8,
    pub resize: Resize,
    /// Null: using the preset leaves this choice as it is.
    pub metadata: Option<MetadataMode>,
    /// Null: using the preset leaves the folder as it is.
    pub dest: Option<PathBuf>,
}

/// The export presets and where the kept choices stand among them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportPresets {
    /// The built-in ones, then the person's own, oldest first.
    pub presets: Vec<ExportPreset>,
    /// The preset the kept choices are equal to.
    pub current: Option<String>,
    /// The preset used last, when the choices were changed since and are equal to none.
    pub changed_from: Option<String>,
    /// The kept choices: `export_settings` with the kept folder in `dest` (empty: none chosen yet).
    pub settings: ExportSettings,
    /// Folders exported to that are there now, the latest first.
    pub recent_dests: Vec<PathBuf>,
}

impl ExportPreset {
    fn apply(&self, s: &mut ExportSettings) {
        s.format = self.format;
        s.quality = self.quality;
        s.resize = self.resize;
        s.metadata = self.metadata.unwrap_or(s.metadata);
        if let Some(d) = &self.dest {
            s.dest.clone_from(d);
        }
    }

    /// Would `s` write the same files to the same folder? Quality and metadata count for JPEG only (`same_output`).
    fn matches(&self, s: &ExportSettings) -> bool {
        self.format == s.format
            && self.resize == s.resize
            && self.dest.as_ref().is_none_or(|d| *d == s.dest)
            && (s.format != ExportFormat::Jpeg
                || (self.quality == s.quality && self.metadata.is_none_or(|m| m == s.metadata)))
    }
}

fn built_in() -> [ExportPreset; 3] {
    [
        ("Full size", 90, Resize::Original),
        ("Messages", 80, Resize::LongEdge(2048)),
        ("Print", 100, Resize::Original),
    ]
    .map(|(name, quality, resize)| ExportPreset {
        name: name.into(),
        built_in: true,
        format: ExportFormat::Jpeg,
        quality,
        resize,
        metadata: None,
        dest: None,
    })
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn valid_name(n: &str) -> bool {
    n.trim() == n
        && (1..=MAX_NAME).contains(&n.chars().count())
        && !n.chars().any(|c| c.is_control() || is_bidi(c))
}

/// What the local setting `export_presets` may hold.
pub(crate) fn valid_own_presets(own: &[ExportPreset]) -> bool {
    let built_in = built_in();
    own.len() <= MAX_OWN
        && own.iter().enumerate().all(|(i, p)| {
            let mut s = ExportSettings::default();
            p.apply(&mut s);
            let mut others = built_in.iter().chain(own.iter().take(i));
            valid_name(&p.name)
                && !p.built_in
                && validate_settings(&s).is_ok()
                && p.dest.as_deref().is_none_or(Path::is_absolute)
                && !others.any(|o| same_name(&o.name, &p.name))
        })
}

/// A list that cannot be read is an error, so that nothing is saved over it.
fn own(lib: &Library) -> Result<Vec<ExportPreset>, EditError> {
    match lib.local_setting(OWN)? {
        None => Ok(Vec::new()),
        Some(v) => serde_json::from_value(v).map_err(|e| EditError::LibraryIo {
            cause: format!("the export presets cannot be read: {e}"),
        }),
    }
}

fn all(lib: &Library) -> Result<Vec<ExportPreset>, EditError> {
    Ok(built_in().into_iter().chain(own(lib)?).collect())
}

fn find(lib: &Library, name: &str) -> Result<ExportPreset, ExportError> {
    all(lib)?
        .into_iter()
        .find(|p| same_name(&p.name, name))
        .ok_or_else(|| setting("preset", &format!("there is none called \"{name}\"")))
}

/// The kept choices as an export uses them.
fn kept(lib: &Library) -> Result<ExportSettings, EditError> {
    let settings = lib.settings()?;
    let mut s: ExportSettings = settings
        .get("export_settings")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    if let Some(Value::String(d)) = lib.local_setting("export_dest")? {
        s.dest = d.into();
    }
    Ok(s)
}

fn recent(lib: &Library) -> Result<Vec<PathBuf>, EditError> {
    let mut last: HashMap<PathBuf, String> = HashMap::new();
    for r in lib.export_rows()? {
        if let (ExportRowState::Done, Some(d)) = (r.meta.state, r.path.parent()) {
            let at = last.entry(d.to_path_buf()).or_default();
            if *at < r.exported_at {
                *at = r.exported_at;
            }
        }
    }
    let mut dirs: Vec<(String, PathBuf)> = last.into_iter().map(|(d, at)| (at, d)).collect();
    dirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let there = dirs.into_iter().map(|(_, d)| d).filter(|d| d.is_dir());
    Ok(there.take(MAX_RECENT).collect())
}

pub fn export_presets(lib: &Library) -> Result<ExportPresets, ExportError> {
    let presets = all(lib)?;
    let settings = kept(lib)?;
    let last = lib.local_setting(LAST)?;
    let last = last.as_ref().and_then(Value::as_str);
    let last = presets
        .iter()
        .find(|p| last.is_some_and(|n| same_name(n, &p.name)));
    let current = last
        .into_iter()
        .chain(&presets)
        .find(|p| p.matches(&settings))
        .map(|p| p.name.clone());
    Ok(ExportPresets {
        changed_from: match current {
            Some(_) => None,
            None => last.map(|p| p.name.clone()),
        },
        current,
        recent_dests: recent(lib)?,
        settings,
        presets,
    })
}

/// The kept choices with the preset `name` in their place, which stay as they are. The photos and the speed are the
/// caller's: `scope` and `jobs` are the defaults.
pub fn preset_settings(lib: &Library, name: &str) -> Result<ExportSettings, ExportError> {
    let mut s = kept(lib)?;
    find(lib, name)?.apply(&mut s);
    let ExportSettings { scope, jobs, .. } = ExportSettings::default();
    Ok(ExportSettings { scope, jobs, ..s })
}

/// Makes the choices of the preset `name` the kept ones. Returns the synced settings that changed.
pub fn preset_use(lib: &Library, name: &str) -> Result<Vec<String>, ExportError> {
    let p = find(lib, name)?;
    let mut s = kept(lib)?;
    p.apply(&mut s);
    let changed = lib.set_setting(Setting::ExportSettings(s))?;
    if let Some(d) = &p.dest {
        lib.set_local_setting("export_dest", &json!(d))?;
    }
    lib.set_local_setting(LAST, &json!(p.name))?;
    Ok(changed)
}

/// Keeps the choices `s` as the person's preset `name`; an empty `dest` leaves the folder out of it. A name that is
/// taken is refused: nothing is replaced.
pub fn preset_save(lib: &Library, name: &str, s: &ExportSettings) -> Result<(), ExportError> {
    let refuse = |why: &str| Err(setting("preset", why));
    let name = name.trim();
    if !valid_name(name) {
        return refuse(&format!("give it a name of 1 to {MAX_NAME} characters"));
    }
    validate_settings(s)?;
    let mut own = own(lib)?;
    if let Some(p) = built_in()
        .iter()
        .chain(&own)
        .find(|p| same_name(&p.name, name))
    {
        return refuse(&format!("there is already one called \"{}\"", p.name));
    }
    if own.len() >= MAX_OWN {
        return refuse(&format!("there are already {MAX_OWN}; remove one first"));
    }
    let dest = Some(&s.dest).filter(|d| !d.as_os_str().is_empty());
    if dest.is_some_and(|d| !d.is_absolute()) {
        return refuse("the folder must be a full path");
    }
    let new = ExportPreset {
        name: name.into(),
        built_in: false,
        format: s.format,
        quality: s.quality,
        resize: s.resize,
        metadata: Some(s.metadata),
        dest: dest.cloned(),
    };
    let in_use = new.matches(&kept(lib)?);
    own.push(new);
    lib.set_local_setting(OWN, &json!(own))?;
    if in_use {
        lib.set_local_setting(LAST, &json!(name))?;
    }
    Ok(())
}

/// Removes one of the person's own presets; the kept choices stay as they are.
pub fn preset_remove(lib: &Library, name: &str) -> Result<(), ExportError> {
    let p = find(lib, name)?;
    if p.built_in {
        let why = format!("\"{}\" comes with rawflow and cannot be removed", p.name);
        return Err(setting("preset", &why));
    }
    let mut own = own(lib)?;
    own.retain(|o| !same_name(&o.name, name));
    Ok(lib.set_local_setting(OWN, &json!(own))?)
}
