// SPDX-License-Identifier: GPL-3.0-or-later
//! Preset schema 2 and 3 (spec S06 §2.1–2.3, §2.5–2.6, §3.1–3.5): the types, `parse` (schema 1 by migration,
//! schema 2 and 3 strict), `validate`, canonical JSON, `fingerprint`, `same` and `slug`, and the
//! `PresetError` enum of the whole preset and share feature (§4).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{self, round4, AutoWb, Curve, EditDoc, EditError, Group, Op};
use crate::library::Library;
use crate::look as v1;
use crate::lut::Lut;
use crate::{presets, shoot};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use crate::presets::{PresetEntry, PresetState};

/// Largest preset file, in bytes (S06 §3.1).
pub const MAX_BYTES: usize = 64 * 1024;

// ---------- errors ----------

/// One enum for presets and sharing: the codes of S06 §4 plus the library's own (`Library`).
#[derive(Debug, Clone, PartialEq)]
pub enum PresetError {
    Invalid { path: String, why: String },
    Newer { schema: u64 },
    ReservedId { id: String },
    Builtin,
    Unknown { id: String },
    Io { cause: String, why: Option<String> },
    ShareCorrupt,
    ShareNewer,
    ShareTooLarge,
    ShareQrTooLong,
    ShareLut,
    ShareArchive,
    QrNotFound,
    Library(EditError),
}

impl PresetError {
    /// Stable code (S06 §4); a library error keeps its own.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => "E_PRESET_INVALID",
            Self::Newer { .. } => "E_PRESET_NEWER",
            Self::ReservedId { .. } => "E_PRESET_RESERVED_ID",
            Self::Builtin => "E_PRESET_BUILTIN",
            Self::Unknown { .. } => "E_PRESET_UNKNOWN",
            Self::Io { .. } => "E_PRESET_IO",
            Self::ShareCorrupt => "E_SHARE_CORRUPT",
            Self::ShareNewer => "E_SHARE_NEWER",
            Self::ShareTooLarge => "E_SHARE_TOO_LARGE",
            Self::ShareQrTooLong => "E_SHARE_QR_TOO_LONG",
            Self::ShareLut => "E_SHARE_LUT",
            Self::ShareArchive => "E_SHARE_ARCHIVE",
            Self::QrNotFound => "E_QR_NOT_FOUND",
            Self::Library(e) => e.code(),
        }
    }

    /// The named data as a JSON object (`{}` when none), keyed as S06 §4 names it.
    pub fn detail(&self) -> Value {
        match self {
            Self::Invalid { path, why } => json!({ "path": path, "why": why }),
            Self::Newer { schema } => json!({ "schema": schema }),
            Self::ReservedId { id } | Self::Unknown { id } => json!({ "id": id }),
            Self::Io { cause, why } => json!({ "cause": cause, "why": why }),
            Self::Library(e) => e.detail(),
            _ => json!({}),
        }
    }
}

impl std::fmt::Display for PresetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { path, why } => write!(f, "Not a valid preset: {path}: {why}."),
            Self::Newer { .. } => write!(
                f,
                "This preset was made by a newer rawflow. Update rawflow to use it."
            ),
            Self::ReservedId { id } => write!(
                f,
                "The id `{id}` belongs to a built-in preset, so this file was not loaded."
            ),
            Self::Builtin => write!(
                f,
                "Built-in presets cannot be changed or deleted. You can hide this one."
            ),
            Self::Unknown { .. } => write!(f, "No such preset."),
            Self::Io { cause, why } => match why.as_deref() {
                Some("exists") => write!(f, "A file with this name already exists."),
                Some("protected") => write!(f, "This file cannot be replaced."),
                _ => write!(
                    f,
                    "The preset could not be saved or read: {cause}. Nothing was changed."
                ),
            },
            Self::ShareCorrupt => write!(
                f,
                "This code is damaged or is not a rawflow preset code. Copy it again in full."
            ),
            Self::ShareNewer => write!(
                f,
                "This code was made by a newer rawflow. Update rawflow to import it."
            ),
            Self::ShareTooLarge => {
                write!(f, "This preset or code is too large to share or import.")
            }
            Self::ShareQrTooLong => write!(
                f,
                "This preset is too detailed for a QR code. Share the code or the file."
            ),
            Self::ShareLut => write!(f, "Share this preset as a file."),
            Self::ShareArchive => write!(
                f,
                "This file is not a valid preset file. It was not opened."
            ),
            Self::QrNotFound => write!(f, "No QR code was found in this image."),
            Self::Library(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PresetError {}

impl From<EditError> for PresetError {
    fn from(e: EditError) -> Self {
        Self::Library(e)
    }
}

fn invalid(path: &str, why: &str) -> PresetError {
    PresetError::Invalid {
        path: path.to_string(),
        why: why.to_string(),
    }
}

/// `prefix` and `path` joined with a dot (either may be empty).
fn join(prefix: &str, path: &str) -> String {
    match (prefix.is_empty(), path.is_empty()) {
        (_, true) => prefix.to_string(),
        (true, _) => path.to_string(),
        _ => format!("{prefix}.{path}"),
    }
}

/// A document error of `edit` as a preset error with `prefix` before its path.
fn from_edit_err(e: EditError, prefix: &str) -> PresetError {
    match e {
        EditError::DocInvalid { path, why } => invalid(&join(prefix, &path), &why),
        EditError::DocRange {
            path,
            value,
            lo,
            hi,
        } => invalid(
            &join(prefix, &path),
            &format!("{} is out of range {lo}..{hi}", short(value)),
        ),
        other => PresetError::Library(other),
    }
}

/// A serde message as `E_PRESET_INVALID`: the path is `path`, with the field serde names appended
/// for an unknown or missing field (`$` when there is no path at all).
fn serde_err(path: &str, e: &serde_json::Error) -> PresetError {
    let msg = e.to_string();
    let (why, name) = serde_why(&msg);
    let at = join(path, name.unwrap_or_default());
    invalid(if at.is_empty() { "$" } else { &at }, why)
}

/// A short reason for a serde message, and the field it names (unknown or missing field).
fn serde_why(msg: &str) -> (&'static str, Option<&str>) {
    let named = msg.split('`').nth(1);
    if msg.starts_with("unknown field") {
        ("unknown field", named)
    } else if msg.starts_with("missing field") {
        ("missing field", named)
    } else if msg.starts_with("unknown variant") {
        ("not an allowed value", None)
    } else {
        ("wrong type", None)
    }
}

/// A number short enough for a message: scientific form when it is huge or tiny.
fn short(v: f64) -> String {
    if v != 0.0 && !(1e-6..1e6).contains(&v.abs()) {
        format!("{v:e}")
    } else {
        v.to_string()
    }
}

/// The path of the first key called `name` in `v`, below `prefix`.
fn find_key(v: &Value, name: &str, prefix: &str) -> Option<String> {
    match v {
        Value::Object(m) => m.iter().find_map(|(k, x)| {
            if k == name {
                Some(join(prefix, k))
            } else {
                find_key(x, name, &join(prefix, k))
            }
        }),
        Value::Array(a) => a.iter().find_map(|x| find_key(x, name, prefix)),
        _ => None,
    }
}

/// An op that does not read: `look.ops[i].<kind>.<field>` for an unknown field, else the op's place.
fn op_err(i: usize, o: &Value, e: &serde_json::Error) -> PresetError {
    let at = format!("look.ops[{i}]");
    let msg = e.to_string();
    let (why, name) = serde_why(&msg);
    let why = if why == "not an allowed value" {
        "not an op a preset can hold"
    } else {
        why
    };
    let kind = match o {
        Value::Object(m) if m.len() == 1 && !msg.starts_with("unknown variant") => m.iter().next(),
        _ => None,
    };
    let Some((kind, inner)) = kind else {
        return invalid(&at, why);
    };
    let base = join(&at, kind);
    let path = name.and_then(|n| find_key(inner, n, &base)).unwrap_or(base);
    invalid(&path, why)
}

// ---------- types (S06 §3.1, §3.3) ----------

/// The 11 categories of the catalogue; `utility` when absent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    FilmColour,
    BlackAndWhite,
    Portrait,
    Landscape,
    Cinematic,
    Vintage,
    TravelStreet,
    FoodLifestyle,
    Night,
    WarmCool,
    #[default]
    Utility,
}

impl Category {
    /// The kebab-case id written in the file.
    pub fn id(self) -> &'static str {
        match self {
            Self::FilmColour => "film-colour",
            Self::BlackAndWhite => "black-and-white",
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
            Self::Cinematic => "cinematic",
            Self::Vintage => "vintage",
            Self::TravelStreet => "travel-street",
            Self::FoodLifestyle => "food-lifestyle",
            Self::Night => "night",
            Self::WarmCool => "warm-cool",
            Self::Utility => "utility",
        }
    }

    /// The name the shelves and rows show.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::FilmColour => "Film colour",
            Self::BlackAndWhite => "Black & white",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
            Self::Cinematic => "Cinematic",
            Self::Vintage => "Vintage",
            Self::TravelStreet => "Travel / street",
            Self::FoodLifestyle => "Food / lifestyle",
            Self::Night => "Night",
            Self::WarmCool => "Warm / cool",
            Self::Utility => "Utility",
        }
    }
}

/// The display name of a category's kebab id: "" is Utility, an unknown id is shown as it is.
pub fn category_name(id: &str) -> String {
    const ALL: [Category; 11] = [
        Category::FilmColour,
        Category::BlackAndWhite,
        Category::Portrait,
        Category::Landscape,
        Category::Cinematic,
        Category::Vintage,
        Category::TravelStreet,
        Category::FoodLifestyle,
        Category::Night,
        Category::WarmCool,
        Category::Utility,
    ];
    if id.is_empty() {
        return Category::Utility.display_name().to_string();
    }
    ALL.iter()
        .find(|c| c.id() == id)
        .map_or_else(|| id.to_string(), |c| c.display_name().to_string())
}

/// What the render does before the look: the exposure target and the white-balance help (S01 §2.8:
/// no `subject_lift`, that is the photo's).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Normalize {
    #[serde(skip_serializing_if = "is_zero")]
    pub exposure_target_ev: f64,
    #[serde(skip_serializing_if = "is_assist")]
    pub auto_wb: AutoWb,
}

impl Default for Normalize {
    fn default() -> Self {
        Self {
            exposure_target_ev: 0.0,
            auto_wb: AutoWb::Assist,
        }
    }
}

impl Normalize {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A partial S01 document: `basic`, `curve`, `detail`, `effects` ops only (S06 §2.2).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PresetLook {
    pub ops: Vec<Op>,
}

impl PresetLook {
    fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LutRef {
    /// A plain name `<name>.cube` or `luts/<name>.cube`, relative to the preset file.
    pub file: String,
    pub input_space: String,
    pub strength: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// website / x / instagram / github …; a value is null when unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<BTreeMap<String, Option<String>>>,
}

/// One entry of a lineage list, nearest parent first (S06 §3.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DerivedFrom {
    pub id: String,
    pub version: String,
    pub name: String,
    pub authors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribution {
    pub authors: Vec<Author>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trademark_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieved: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_url: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub verified: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived_from: Vec<DerivedFrom>,
}

/// A preset of schema 2 or 3, fields in the order of S06 §3.1 (which is the canonical key order).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preset {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "is_utility")]
    pub category: Category,
    #[serde(skip_serializing_if = "Normalize::is_default")]
    pub normalize: Normalize,
    #[serde(skip_serializing_if = "PresetLook::is_empty")]
    pub look: PresetLook,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<LutRef>,
    pub attribution: Attribution,
}

impl Preset {
    /// `id@version`: what a photo's edit document stores.
    pub fn key(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_assist(v: &AutoWb) -> bool {
    *v == AutoWb::Assist
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_utility(v: &Category) -> bool {
    *v == Category::Utility
}

// ---------- parse ----------

/// Read a preset from a user folder, an import, a code or a file (S06 §2.3, §2.5): schema 1 by
/// migration (§3.2), schema 2 and 3 strictly. The result has the lowest schema that fits, is valid, and `verified` is
/// false.
pub fn parse(s: &str) -> Result<Preset, PresetError> {
    read(s, false)
}

/// `parse` for a file in the built-in folder: `verified` is kept as written.
pub fn parse_builtin(s: &str) -> Result<Preset, PresetError> {
    read(s, true)
}

fn read(s: &str, builtin: bool) -> Result<Preset, PresetError> {
    if s.len() > MAX_BYTES {
        return Err(invalid("$", "over 64 KiB"));
    }
    let val: Value = serde_json::from_str(s).map_err(|_| invalid("$", "not JSON"))?;
    let Value::Object(m) = val else {
        return Err(invalid("$", "not an object"));
    };
    // `schema` is read first and alone: a newer file is never partly read.
    let schema = match m.get("schema") {
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    };
    let mut p = match schema {
        Some(1) => migrate(m)?,
        Some(2 | 3) => from_map(m)?,
        Some(n) if n > 3 => return Err(PresetError::Newer { schema: n }),
        _ => return Err(invalid("schema", "must be 1, 2 or 3")),
    };
    if !builtin {
        p.attribution.verified = false;
    }
    validate(&p)?;
    Ok(p)
}

/// The field `key` of `m` as `T`, removed from `m`; absent is `None`.
fn take<T: serde::de::DeserializeOwned>(
    m: &mut Map<String, Value>,
    key: &str,
) -> Result<Option<T>, PresetError> {
    match m.remove(key) {
        None => Ok(None),
        Some(v) => serde_json::from_value(v)
            .map(Some)
            .map_err(|e| serde_err(key, &e)),
    }
}

fn need<T: serde::de::DeserializeOwned>(
    m: &mut Map<String, Value>,
    key: &str,
) -> Result<T, PresetError> {
    take(m, key)?.ok_or_else(|| invalid(key, "missing field"))
}

/// The lowest schema that can express `ops`: 3 for a field that came with document version 3 (S06 §2.3).
pub(crate) fn schema_of(ops: &[Op]) -> u32 {
    EditDoc {
        ops: ops.to_vec(),
        ..Default::default()
    }
    .min_version()
}

fn from_map(mut m: Map<String, Value>) -> Result<Preset, PresetError> {
    m.remove("schema");
    let id = need(&mut m, "id")?;
    let name = need(&mut m, "name")?;
    let version = need(&mut m, "version")?;
    let description = take(&mut m, "description")?;
    let tags = take(&mut m, "tags")?.unwrap_or_default();
    let category = take(&mut m, "category")?.unwrap_or_default();
    let normalize = match m.remove("normalize") {
        None => Normalize::default(),
        Some(v) => {
            let Value::Object(mut nm) = v else {
                return Err(invalid("normalize", "wrong type"));
            };
            let auto_wb = nm
                .remove("auto_wb")
                .map(|a| {
                    serde_json::from_value::<AutoWb>(a)
                        .map_err(|e| serde_err("normalize.auto_wb", &e))
                })
                .transpose()?;
            let mut n: edit::Normalize = serde_json::from_value(Value::Object(nm))
                .map_err(|e| serde_err("normalize", &e))?;
            n.auto_wb = auto_wb;
            edit::validate_preset_normalize(&n).map_err(|e| from_edit_err(e, ""))?;
            Normalize {
                exposure_target_ev: n.exposure_target_ev.unwrap_or(0.0),
                auto_wb: n.auto_wb.unwrap_or(AutoWb::Assist),
            }
        }
    };
    let look = match m.remove("look") {
        None => PresetLook::default(),
        Some(v) => look_of(v)?,
    };
    let lut = take(&mut m, "lut")?;
    let attribution = attribution_of(&mut m)?;
    if let Some(k) = m.keys().next() {
        return Err(invalid(k, "unknown field"));
    }
    Ok(Preset {
        schema: schema_of(&look.ops),
        id,
        name,
        version,
        description,
        tags,
        category,
        normalize,
        look,
        lut,
        attribution,
    })
}

/// `attribution`, its authors read one by one so an error names `attribution.authors[i].<field>`.
fn attribution_of(m: &mut Map<String, Value>) -> Result<Attribution, PresetError> {
    let Some(v) = m.remove("attribution") else {
        return Err(invalid("attribution", "missing field"));
    };
    let Value::Object(mut am) = v else {
        return Err(invalid("attribution", "wrong type"));
    };
    let authors = match am.remove("authors") {
        None => return Err(invalid("attribution.authors", "missing field")),
        Some(Value::Array(a)) => a
            .into_iter()
            .enumerate()
            .map(|(i, x)| {
                serde_json::from_value::<Author>(x)
                    .map_err(|e| serde_err(&format!("attribution.authors[{i}]"), &e))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(invalid("attribution.authors", "wrong type")),
    };
    let mut a: Attribution = serde_json::from_value(Value::Object({
        am.insert("authors".to_string(), Value::Array(Vec::new()));
        am
    }))
    .map_err(|e| serde_err("attribution", &e))?;
    a.authors = authors;
    Ok(a)
}

fn look_of(v: Value) -> Result<PresetLook, PresetError> {
    let Value::Object(mut m) = v else {
        return Err(invalid("look", "wrong type"));
    };
    let ops = match m.remove("ops") {
        None => Vec::new(),
        Some(Value::Array(a)) => a
            .into_iter()
            .enumerate()
            .map(|(i, o)| serde_json::from_value::<Op>(o.clone()).map_err(|e| op_err(i, &o, &e)))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(invalid("look.ops", "wrong type")),
    };
    if let Some(k) = m.keys().next() {
        return Err(invalid(&format!("look.{k}"), "unknown field"));
    }
    Ok(PresetLook { ops })
}

/// Schema 1 → schema 2 (S06 §3.2).
fn migrate(mut m: Map<String, Value>) -> Result<Preset, PresetError> {
    // `adjust` is read on its own so an error names `adjust.<field>`.
    let adjust = m
        .remove("adjust")
        .map(|a| serde_json::from_value::<v1::Basic>(a).map_err(|e| serde_err("adjust", &e)))
        .transpose()?;
    let mut old: v1::Preset =
        serde_json::from_value(Value::Object(m)).map_err(|e| serde_err("", &e))?;
    old.adjust = adjust.unwrap_or_default();
    let a = old.attribution;
    let mut notes = a.notes;
    let mut derived_from = Vec::new();
    for (i, d) in a.derived_from.iter().enumerate() {
        let at = format!("attribution.derived_from[{i}]");
        let Value::Object(o) = d else {
            return Err(invalid(&at, "wrong type"));
        };
        let text = |k: &str| match o.get(k) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(invalid(&join(&at, k), "wrong type")),
        };
        derived_from.push(DerivedFrom {
            id: String::new(),
            version: String::new(),
            name: text("name")?.unwrap_or_default(),
            authors: Vec::new(),
        });
        for k in ["license", "source_url", "changes"] {
            if let Some(line) = text(k)? {
                // One line each: a control or bidirectional character becomes a space.
                let line: String = line
                    .chars()
                    .map(|c| if bad_char(c, false) { ' ' } else { c })
                    .collect();
                notes = Some(match notes {
                    Some(n) => format!("{n}\n{line}"),
                    None => line,
                });
            }
        }
    }
    let adjust = v1::EditDoc {
        ops: vec![v1::Op::Basic(old.adjust)],
        ..Default::default()
    };
    let ops = edit::from_v1(&adjust)
        .map_err(|e| from_edit_err(e, ""))?
        .ops;
    Ok(Preset {
        schema: 2,
        id: old.id,
        name: old.name,
        version: old.version,
        description: old.description,
        tags: old.tags,
        category: Category::Utility,
        normalize: Normalize {
            exposure_target_ev: old.normalize.exposure_target_ev,
            auto_wb: old.normalize.auto_wb.into(),
        },
        look: PresetLook { ops },
        lut: old.lut.map(|l| LutRef {
            file: l.file,
            input_space: l.input_space,
            strength: l.strength,
        }),
        attribution: Attribution {
            authors: a
                .authors
                .into_iter()
                .map(|x| Author {
                    name: x.name,
                    role: x.role,
                    links: x.links,
                })
                .collect(),
            license: a.license,
            notes,
            copyright: a.copyright,
            trademark_note: a.trademark_note,
            verified_by: a.verified_by,
            source_commit: a.source_commit,
            retrieved: a.retrieved,
            source_url: a.source_url,
            license_url: a.license_url,
            verified: a.verified,
            derived_from,
        },
    })
}

// ---------- validate ----------

fn bad_char(c: char, newline_ok: bool) -> bool {
    match c {
        '\n' => !newline_ok,
        '\u{0}'..='\u{1f}' | '\u{7f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
        _ => false,
    }
}

/// `s` holds `min..=max` characters and no control or bidirectional character.
fn text(path: &str, s: &str, min: usize, max: usize, newline_ok: bool) -> Result<(), PresetError> {
    let n = s.chars().count();
    if n < min || n > max {
        return Err(invalid(
            path,
            &if min == 0 {
                format!("must be at most {max} characters")
            } else {
                format!("must be {min} to {max} characters")
            },
        ));
    }
    if s.chars().any(|c| bad_char(c, newline_ok)) {
        return Err(invalid(path, "holds a control or bidirectional character"));
    }
    Ok(())
}

fn opt_text(
    path: &str,
    s: &Option<String>,
    max: usize,
    newline_ok: bool,
) -> Result<(), PresetError> {
    s.as_deref()
        .map_or(Ok(()), |s| text(path, s, 0, max, newline_ok))
}

fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn version_ok(s: &str) -> bool {
    let mut it = s.split('.');
    let parts = (it.next(), it.next(), it.next(), it.next());
    s.len() <= 14
        && matches!(parts, (Some(a), Some(b), Some(c), None)
            if [a, b, c].iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())))
}

fn plain_lut(name: &str) -> bool {
    name.strip_suffix(".cube").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

fn within(path: &str, v: f64, lo: f64, hi: f64) -> Result<(), PresetError> {
    if (lo..=hi).contains(&v) {
        Ok(())
    } else {
        Err(invalid(
            path,
            &format!("{} is out of range {lo}..{hi}", short(v)),
        ))
    }
}

/// Every rule of S06 §3.1 and §3.3, and S01 §3.2 for `look.ops` (S06 §2.2).
pub fn validate(p: &Preset) -> Result<(), PresetError> {
    if !matches!(p.schema, 2 | 3) {
        return Err(invalid("schema", "must be 2 or 3"));
    }
    if !id_ok(&p.id) {
        return Err(invalid(
            "id",
            "must be 1 to 64 bytes of lowercase letters, digits and '-'",
        ));
    }
    text("name", &p.name, 1, 60, false)?;
    if p.name.trim().is_empty() {
        return Err(invalid("name", "must hold a character that is not a space"));
    }
    if !version_ok(&p.version) {
        return Err(invalid(
            "version",
            "must be MAJOR.MINOR.PATCH of digits, at most 14 bytes",
        ));
    }
    opt_text("description", &p.description, 280, false)?;
    if p.tags.len() > 8 {
        return Err(invalid("tags", "at most 8 tags"));
    }
    for (i, t) in p.tags.iter().enumerate() {
        text(&format!("tags[{i}]"), t, 1, 24, false)?;
    }
    within(
        "normalize.exposure_target_ev",
        p.normalize.exposure_target_ev,
        -2.0,
        2.0,
    )?;
    for (i, op) in p.look.ops.iter().enumerate() {
        let at = format!("look.ops[{i}]");
        if p.look
            .ops
            .iter()
            .take(i)
            .any(|o| std::mem::discriminant(o) == std::mem::discriminant(op))
        {
            return Err(invalid(&at, "two ops of the same kind"));
        }
        edit::validate_preset_ops(std::slice::from_ref(op)).map_err(|e| match e {
            // An excluded op is named by its position; an excluded field by its path inside it.
            EditError::DocInvalid { path, why }
                if matches!(path.as_str(), "geometry" | "optics" | "retouch" | "local") =>
            {
                invalid(&at, &why)
            }
            e => from_edit_err(e, &at),
        })?;
        let one = EditDoc {
            ops: vec![op.clone()],
            ..Default::default()
        };
        one.validate().map_err(|e| from_edit_err(e, &at))?;
    }
    if let Some(l) = &p.lut {
        if !plain_lut(l.file.strip_prefix("luts/").unwrap_or(&l.file)) {
            return Err(invalid(
                "lut.file",
                "must be <name>.cube or luts/<name>.cube, name of a-z 0-9 -",
            ));
        }
        if l.input_space != "srgb_display" {
            return Err(invalid("lut.input_space", "must be srgb_display"));
        }
        within("lut.strength", l.strength, 0.0, 1.5)?;
    }
    attribution(&p.attribution)?;
    if to_canonical_json(p).len() > MAX_BYTES {
        return Err(invalid("$", "over 64 KiB"));
    }
    Ok(())
}

fn attribution(a: &Attribution) -> Result<(), PresetError> {
    if a.authors.len() > 8 {
        return Err(invalid("attribution.authors", "at most 8 authors"));
    }
    for (i, x) in a.authors.iter().enumerate() {
        let at = format!("attribution.authors[{i}]");
        text(&join(&at, "name"), &x.name, 1, 80, false)?;
        opt_text(&join(&at, "role"), &x.role, 40, false)?;
        let Some(links) = &x.links else { continue };
        let at = join(&at, "links");
        if links.len() > 8 {
            return Err(invalid(&at, "at most 8 links"));
        }
        for (k, v) in links {
            text(&at, k, 1, 24, false)?;
            opt_text(&join(&at, k), v, 300, false)?;
        }
    }
    opt_text("attribution.license", &a.license, 64, false)?;
    opt_text("attribution.notes", &a.notes, 1000, true)?;
    for (path, v) in [
        ("attribution.copyright", &a.copyright),
        ("attribution.trademark_note", &a.trademark_note),
        ("attribution.verified_by", &a.verified_by),
        ("attribution.source_commit", &a.source_commit),
        ("attribution.retrieved", &a.retrieved),
    ] {
        opt_text(path, v, 200, false)?;
    }
    opt_text("attribution.source_url", &a.source_url, 300, false)?;
    opt_text("attribution.license_url", &a.license_url, 300, false)?;
    if a.derived_from.len() > 8 {
        return Err(invalid("attribution.derived_from", "at most 8 entries"));
    }
    for (i, d) in a.derived_from.iter().enumerate() {
        let at = format!("attribution.derived_from[{i}]");
        if !d.id.is_empty() && !id_ok(&d.id) {
            return Err(invalid(&join(&at, "id"), "must be an id or empty"));
        }
        if !d.version.is_empty() && !version_ok(&d.version) {
            return Err(invalid(&join(&at, "version"), "must be a version or empty"));
        }
        text(&join(&at, "name"), &d.name, 0, 60, false)?;
        if d.authors.len() > 8 {
            return Err(invalid(&join(&at, "authors"), "at most 8 authors"));
        }
        for n in &d.authors {
            text(&join(&at, "authors"), n, 0, 80, false)?;
        }
    }
    Ok(())
}

// ---------- canonical JSON, fingerprint, same, slug ----------

/// `p` as it is written: the lowest schema that fits and `look.ops` in canonical order with defaults left out.
fn canonical(p: &Preset) -> Preset {
    let mut c = p.clone();
    c.schema = schema_of(&p.look.ops);
    c.look.ops = EditDoc {
        ops: p.look.ops.clone(),
        ..Default::default()
    }
    .canonical()
    .ops;
    c
}

/// Canonical minified JSON (S06 §3.1): keys in the order of the tables, defaults left out, `look.ops`
/// canonical per S01 §3.1. Callers validate first: a non-finite number has no JSON form.
pub fn to_canonical_json(p: &Preset) -> String {
    // Cannot fail: string keys, and finite numbers for a validated preset.
    serde_json::to_string(&canonical(p)).unwrap_or_else(|e| {
        debug_assert!(false, "canonical preset does not serialise: {e}");
        String::new()
    })
}

#[derive(Serialize)]
struct FingerprintLut<'a> {
    input_space: &'a str,
    strength: f64,
}

#[derive(Serialize)]
struct FingerprintBody<'a> {
    #[serde(skip_serializing_if = "Normalize::is_default")]
    normalize: Normalize,
    #[serde(skip_serializing_if = "PresetLook::is_empty")]
    look: PresetLook,
    #[serde(skip_serializing_if = "Option::is_none")]
    lut: Option<FingerprintLut<'a>>,
}

/// Content fingerprint (S06 §2.6), the first 16 hex characters: BLAKE3 of the canonical JSON of
/// `{normalize, look, lut: {input_space, strength}}`, one 0 byte, then the LUT bytes.
pub fn fingerprint(p: &Preset, lut: Option<&[u8]>) -> String {
    let c = canonical(p);
    let body = FingerprintBody {
        normalize: c.normalize,
        look: c.look,
        lut: c.lut.as_ref().map(|l| FingerprintLut {
            input_space: &l.input_space,
            strength: l.strength,
        }),
    };
    // Cannot fail: string keys, and finite numbers for a validated preset.
    let json = serde_json::to_string(&body).unwrap_or_default();
    let mut h = blake3::Hasher::new();
    h.update(json.as_bytes());
    h.update(&[0]);
    if let Some(bytes) = lut {
        h.update(bytes);
    }
    h.finalize().to_hex().chars().take(16).collect()
}

/// "Identical content" (S06 §2.5): equal canonical JSON after `verified` is false, `verified_by`
/// is removed and `lut.file` is `<id>.cube` on both sides, and equal LUT bytes.
pub fn same(a: &Preset, a_lut: Option<&[u8]>, b: &Preset, b_lut: Option<&[u8]>) -> bool {
    let plain = |p: &Preset| {
        let mut c = p.clone();
        c.attribution.verified = false;
        c.attribution.verified_by = None;
        let file = format!("{}.cube", c.id);
        if let Some(l) = &mut c.lut {
            l.file = file;
        }
        to_canonical_json(&c)
    };
    plain(a) == plain(b) && a_lut == b_lut
}

/// A file-name-safe id from a name (S06 §3.4).
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    // Only ASCII is left, so any byte count is a character boundary.
    out.truncate(50);
    if out.is_empty() {
        "preset".to_string()
    } else {
        out
    }
}

// ---------- the user folder (S06 §2.4, §3.4) ----------

/// `<data_dir>/presets`: the user's presets (`<id>.json`); their LUTs are in `luts/` below it.
pub fn user_dir() -> PathBuf {
    shoot::data_dir().join("presets")
}

fn io(e: impl std::fmt::Display) -> PresetError {
    PresetError::Io {
        cause: e.to_string(),
        why: None,
    }
}

/// What a file of the user folder is.
pub(crate) enum UserKind {
    Ok(Box<Preset>),
    /// `schema` above 3: listed greyed, never read further and never modified.
    Newer,
    Problem(PresetError),
}

pub(crate) struct UserFile {
    pub file: String,
    pub kind: UserKind,
}

/// `<id>.json` in the user folder; `None` for a string that is not an id.
fn user_json(id: &str) -> Option<PathBuf> {
    id_ok(id).then(|| user_dir().join(format!("{id}.json")))
}

/// A file of the user preset `id` is there: its JSON or its LUT (what `finish_deletes` removes).
pub(crate) fn installed(id: &str) -> bool {
    let cube = || user_dir().join(format!("luts/{id}.cube"));
    user_json(id).is_some_and(|p| p.exists() || cube().exists())
}

/// Every `*.json` file of the user folder, by file name, read with `parse`: a file that fails, or
/// carries a built-in id, or is not named for its id, is a `Problem`.
pub(crate) fn read_user_folder() -> Vec<UserFile> {
    let dir = user_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    names.sort();
    let reserved = presets::builtin_ids();
    names
        .into_iter()
        .map(|file| {
            let kind = read_user_file(&dir.join(&file), &file, &reserved);
            UserFile { file, kind }
        })
        .collect()
}

fn read_user_file(path: &Path, file: &str, reserved: &HashSet<String>) -> UserKind {
    let text = match std::fs::read(path).map(String::from_utf8) {
        Ok(Ok(t)) => t,
        Ok(Err(_)) => return UserKind::Problem(invalid("$", "not JSON")),
        Err(e) => return UserKind::Problem(io(e)),
    };
    match parse(&text) {
        Err(PresetError::Newer { .. }) => UserKind::Newer,
        Err(e) => UserKind::Problem(e),
        Ok(p) if reserved.contains(&p.id) => {
            UserKind::Problem(PresetError::ReservedId { id: p.id })
        }
        Ok(p) if file != format!("{}.json", p.id) => {
            UserKind::Problem(invalid("id", "must be the name of the file"))
        }
        Ok(p) => UserKind::Ok(Box::new(p)),
    }
}

/// S06 §3.5: the built-in presets, then the user presets, a file that does not load as a `Problem`
/// row whose id is its file name. `schema` above 3 is `NeedsNewer`; a user file with a built-in id is
/// `Problem(E_PRESET_RESERVED_ID)`.
pub fn list(_lib: &Library) -> Vec<PresetEntry> {
    let mut out = presets::list();
    for f in read_user_folder() {
        let row = |name: String, version: String, state: PresetState| PresetEntry {
            id: f.file.clone(),
            name,
            version,
            category: String::new(),
            builtin: false,
            has_lut: false,
            state,
        };
        out.push(match &f.kind {
            UserKind::Newer => row(f.file.clone(), String::new(), PresetState::NeedsNewer),
            UserKind::Problem(e) => row(
                f.file.clone(),
                String::new(),
                PresetState::Problem(e.code().to_string()),
            ),
            UserKind::Ok(p) => {
                let lut_ok = match &p.lut {
                    Some(l) => Lut::load(&user_dir().join(&l.file)).is_ok(),
                    None => true,
                };
                if lut_ok {
                    PresetEntry {
                        id: p.key(),
                        name: p.name.clone(),
                        version: p.version.clone(),
                        category: p.category.id().to_string(),
                        builtin: false,
                        has_lut: p.lut.is_some(),
                        state: PresetState::Ok,
                    }
                } else {
                    row(
                        f.file.clone(),
                        String::new(),
                        PresetState::Problem("E_PRESET_IO".to_string()),
                    )
                }
            }
        });
    }
    out
}

// ---------- install, update, delete (S06 §2.5, §2.8) ----------

/// Serialises install, update and delete inside the process; across processes the exclusive create
/// of the JSON decides (S06 §2.5).
static WRITE: Mutex<()> = Mutex::new(());

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    WRITE.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum InstallOutcome {
    Installed { id: String },
    AlreadyInstalled { id: String },
}

/// `bytes` as a whole file at `path`: written to a unique temporary name, flushed, then renamed over `path`.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), PresetError> {
    let tmp = unique_tmp(path);
    write_tmp(&tmp, bytes).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}

/// `<file>.<pid>-<6 hex>.tmp` beside `path`: no two calls, in one process or two, share one.
fn unique_tmp(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{}.tmp", std::process::id(), hex6()));
    path.with_file_name(name)
}

fn write_tmp(tmp: &Path, bytes: &[u8]) -> Result<(), PresetError> {
    use std::io::Write;
    let mut f = std::fs::File::create(tmp).map_err(io)?;
    f.write_all(bytes).map_err(io)?;
    f.sync_all().map_err(io)
}

/// Removes `*.tmp` files in `dir` that are over an hour old: what a killed run left behind.
fn sweep_tmp(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > std::time::Duration::from_secs(3600));
        if old && e.file_name().to_string_lossy().ends_with(".tmp") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Six lower-case hex digits from std's `RandomState` (plan entry 116).
fn hex6() -> String {
    use std::hash::{BuildHasher, Hasher};
    let n = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    format!("{:06x}", n & 0xff_ffff)
}

/// `slug(name)` + `-` + 6 hex, drawn again while `taken` (S06 §2.5, §3.4). `draw` is the hex source:
/// `install` passes random digits, a test passes fixed ones. `None` after 1000 draws that were all taken.
#[doc(hidden)]
pub fn fresh_id(
    name: &str,
    draw: &mut dyn FnMut() -> String,
    taken: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let base = slug(name);
    (0..1000).find_map(|_| {
        let id = format!("{base}-{}", draw());
        (!taken(&id)).then_some(id)
    })
}

fn entry_of(p: &Preset) -> DerivedFrom {
    DerivedFrom {
        id: p.id.clone(),
        version: p.version.clone(),
        name: p.name.clone(),
        authors: p
            .attribution
            .authors
            .iter()
            .map(|a| a.name.clone())
            .collect(),
    }
}

/// A lineage list without repeats, cut to 8 (S06 §2.5): an entry equal to an earlier one (same id and
/// version; for empty ids, same name) is dropped.
pub fn merge_lineage(entries: Vec<DerivedFrom>) -> Vec<DerivedFrom> {
    let mut out: Vec<DerivedFrom> = Vec::new();
    for e in entries {
        let repeat = out.iter().any(|o| {
            if e.id.is_empty() {
                o.id.is_empty() && o.name == e.name
            } else {
                o.id == e.id && o.version == e.version
            }
        });
        if !repeat {
            out.push(e);
        }
    }
    out.truncate(8);
    out
}

/// A LUT given to `install` matches the preset's `lut` and reads as a LUT.
fn check_lut_bytes(p: &Preset, lut: Option<&[u8]>) -> Result<(), PresetError> {
    match (&p.lut, lut) {
        (None, None) => Ok(()),
        (Some(_), None) => Err(invalid("lut", "the preset names a LUT but none was given")),
        (None, Some(_)) => Err(invalid("lut", "a LUT was given but the preset names none")),
        (Some(_), Some(b)) => {
            if b.len() as u64 > crate::lut::MAX_BYTES {
                return Err(invalid("lut", "over 5 MiB"));
            }
            let text =
                std::str::from_utf8(b).map_err(|_| invalid("lut", "not a .cube text file"))?;
            Lut::parse(text).map(|_| ()).map_err(|e| invalid("lut", &e))
        }
    }
}

/// The built-in preset `id` and its LUT bytes.
fn builtin_preset(id: &str) -> Option<(Preset, Option<Vec<u8>>)> {
    presets::preset_files(&presets::presets_dir())
        .iter()
        .find_map(|f| {
            let p = std::fs::read_to_string(f)
                .ok()
                .and_then(|t| parse_builtin(&t).ok())
                .filter(|p| p.id == id)?;
            let lut = p.lut.as_ref().and_then(|l| {
                std::fs::read(f.parent().unwrap_or(Path::new(".")).join(&l.file)).ok()
            });
            Some((p, lut))
        })
}

/// What an id is now: free, a preset (built-in or installed) with its LUT bytes, or a file that does not read.
enum Existing {
    Free,
    Preset(Box<Preset>, Option<Vec<u8>>),
    Unreadable,
}

fn existing_under(id: &str, reserved: &HashSet<String>) -> Existing {
    if reserved.contains(id) {
        return builtin_preset(id).map_or(Existing::Unreadable, |(p, l)| {
            Existing::Preset(Box::new(p), l)
        });
    }
    let Some(path) = user_json(id).filter(|p| p.exists()) else {
        return Existing::Free;
    };
    match std::fs::read_to_string(path).map(|t| parse(&t)) {
        Ok(Ok(p)) => {
            let lut = p
                .lut
                .as_ref()
                .and_then(|l| std::fs::read(user_dir().join(&l.file)).ok());
            Existing::Preset(Box::new(p), lut)
        }
        _ => Existing::Unreadable,
    }
}

/// Raise `preset_revs` of `id` by 1 for this device and set `vv[device]` to it (S07 §3.4, §2 item 5);
/// with `tombstone` the same transaction writes the delete's tombstone row at that one new `rev`.
fn raise(lib: &Library, id: &str, tombstone: bool) -> Result<RevUndo, PresetError> {
    let device = lib.device_id().to_string();
    Ok(lib.with(|c| {
        let tx = crate::library::write_tx(c)?;
        let prev: Option<(i64, String, String)> = tx
            .query_row(
                "SELECT rev, device, vv FROM preset_revs WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (rev, vv) = prev
            .as_ref()
            .map_or((0, "{}".to_string()), |p| (p.0, p.2.clone()));
        let new = rev + 1;
        let mut map = match serde_json::from_str::<Value>(&vv) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        };
        map.insert(device.clone(), json!(new));
        tx.execute(
            "INSERT INTO preset_revs(id, rev, device, vv) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET rev = excluded.rev, device = excluded.device, vv = excluded.vv",
            params![id, new, device, Value::Object(map).to_string()],
        )?;
        if tombstone {
            // SPEC-GAP: S07 §3.4 wants the device's name; nothing in the library holds one yet
            // (`sync_remote` is S07's), so the device id, which fits its 1–60 characters, stands in.
            tx.execute(
                "INSERT INTO tombstones(kind, key, deleted, rev, device, device_name) VALUES('preset', ?1, 1, ?2, ?3, ?3)
                 ON CONFLICT(kind, key) DO UPDATE SET deleted = 1, rev = excluded.rev, device = excluded.device,
                   device_name = excluded.device_name",
                params![id, new, device],
            )?;
        }
        tx.commit()?;
        Ok(RevUndo {
            id: id.to_string(),
            prev,
            new,
        })
    })?)
}

/// What `raise` changed, so a lost install can put the row back.
struct RevUndo {
    id: String,
    prev: Option<(i64, String, String)>,
    new: i64,
}

/// Puts `preset_revs` back as it was, when the row is still the one `raise` wrote.
fn rollback(lib: &Library, u: &RevUndo) {
    let _ = lib.with(|c| {
        let tx = crate::library::write_tx(c)?;
        let now: Option<i64> = tx
            .query_row("SELECT rev FROM preset_revs WHERE id = ?1", [&u.id], |r| {
                r.get(0)
            })
            .optional()?;
        if now == Some(u.new) {
            match &u.prev {
                Some((rev, device, vv)) => tx.execute(
                    "UPDATE preset_revs SET rev = ?2, device = ?3, vv = ?4 WHERE id = ?1",
                    params![u.id, rev, device, vv],
                )?,
                None => tx.execute("DELETE FROM preset_revs WHERE id = ?1", [&u.id])?,
            };
        }
        tx.commit()?;
        Ok(())
    });
}

/// Drops the preset cache when it goes out of scope, so a changed file shows even after an error.
struct Invalidate;

impl Drop for Invalidate {
    fn drop(&mut self) {
        presets::invalidate();
    }
}

/// S06 §2.5. Validates; a `lut` and its bytes go together. Identical content under an installed or
/// built-in id is `AlreadyInstalled` and touches nothing. A different preset under a taken id is
/// installed under `slug(name)-<6 hex>`, its lineage starting with the original's entry. The `.cube` is
/// written first and the JSON last (published with an exclusive create), so a kill leaves no preset
/// that lists half installed.
pub fn install(
    lib: &Library,
    p: Preset,
    lut: Option<Vec<u8>>,
) -> Result<InstallOutcome, PresetError> {
    validate(&p)?;
    check_lut_bytes(&p, lut.as_deref())?;
    let _inv = Invalidate;
    let _g = write_lock();
    let dir = user_dir();
    std::fs::create_dir_all(dir.join("luts")).map_err(io)?;
    sweep_tmp(&dir);
    sweep_tmp(&dir.join("luts"));
    let reserved = presets::builtin_ids();
    // A second pass only when another process took the id between our check and our create.
    let mut avoid = false;
    for _ in 0..4 {
        let existing = if avoid {
            Existing::Unreadable
        } else {
            existing_under(&p.id, &reserved)
        };
        let (id, original) = match existing {
            Existing::Free => (p.id.clone(), None),
            Existing::Preset(old, old_lut) => {
                if same(&p, lut.as_deref(), &old, old_lut.as_deref()) {
                    return Ok(InstallOutcome::AlreadyInstalled { id: p.id.clone() });
                }
                (fresh_for(&p, &reserved)?, Some(entry_of(&old)))
            }
            Existing::Unreadable => (fresh_for(&p, &reserved)?, None),
        };
        let mut q = p.clone();
        q.id = id.clone();
        if let Some(first) = original {
            let own = p.attribution.derived_from.iter().cloned();
            q.attribution.derived_from = merge_lineage(std::iter::once(first).chain(own).collect());
        }
        if let Some(l) = &mut q.lut {
            l.file = format!("luts/{id}.cube");
        }
        validate(&q)?;
        match publish(lib, &q, lut.as_deref())? {
            Published::Done => return Ok(InstallOutcome::Installed { id }),
            Published::JsonTaken => {}
            Published::LutTaken => avoid = true,
        }
    }
    Err(PresetError::Io {
        cause: format!("the id {} was taken again and again", p.id),
        why: Some("exists".to_string()),
    })
}

/// A fresh id for `p`'s name that no built-in or installed preset has.
fn fresh_for(p: &Preset, reserved: &HashSet<String>) -> Result<String, PresetError> {
    fresh_id(&p.name, &mut hex6, &|c| {
        reserved.contains(c)
            || match user_json(c) {
                Some(f) => f.exists() || user_dir().join(format!("luts/{c}.cube")).exists(),
                None => true,
            }
    })
    .ok_or_else(|| PresetError::Io {
        cause: "no free preset id".to_string(),
        why: Some("exists".to_string()),
    })
}

enum Published {
    Done,
    /// Another install made `<id>.json` meanwhile.
    JsonTaken,
    /// `luts/<id>.cube` exists with other bytes.
    LutTaken,
}

/// `bytes` at `path` by exclusive create: written whole under a unique name, then hard-linked. `Some(true)`
/// when this call made the file, `Some(false)` when it was already there with these bytes, `None` when it
/// is there with other bytes.
fn link_whole(path: &Path, bytes: &[u8]) -> Result<Option<bool>, PresetError> {
    let tmp = unique_tmp(path);
    write_tmp(&tmp, bytes).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    let linked = std::fs::hard_link(&tmp, path);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(Some(true)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok((std::fs::read(path).map_err(io)? == bytes).then_some(false))
        }
        Err(e) => Err(io(e)),
    }
}

/// The files of `q` in order: LUT (exclusive), failpoint, the revision row, the JSON (exclusive). Whatever
/// this call made is removed again when it does not end up owning the id.
fn publish(lib: &Library, q: &Preset, lut: Option<&[u8]>) -> Result<Published, PresetError> {
    let dir = user_dir();
    let lut_path = dir.join("luts").join(format!("{}.cube", q.id));
    let mut lut_made = false;
    if let Some(bytes) = lut {
        match link_whole(&lut_path, bytes)? {
            Some(made) => lut_made = made,
            None => return Ok(Published::LutTaken),
        }
    }
    let r = publish_json(lib, q, &dir);
    if lut_made && !matches!(r, Ok(Published::Done)) {
        let _ = std::fs::remove_file(&lut_path);
    }
    r
}

fn publish_json(lib: &Library, q: &Preset, dir: &Path) -> Result<Published, PresetError> {
    crate::failpoint!("install.after_cube");
    // Before the JSON shows, so a delete's tombstone is always below an install made after it; put back
    // when the JSON is not ours.
    let undo = raise(lib, &q.id, false)?;
    let fin = dir.join(format!("{}.json", q.id));
    match link_whole(&fin, to_canonical_json(q).as_bytes()) {
        Ok(Some(true)) => Ok(Published::Done),
        Ok(_) => {
            rollback(lib, &undo);
            Ok(Published::JsonTaken)
        }
        Err(e) => {
            rollback(lib, &undo);
            Err(e)
        }
    }
}

/// The version with its patch number raised by 1.
fn bump_patch(version: &str) -> Result<String, PresetError> {
    let mut it = version.split('.');
    let next = match (it.next(), it.next(), it.next()) {
        (Some(a), Some(b), Some(c)) => c
            .parse::<u64>()
            .ok()
            .and_then(|c| c.checked_add(1))
            .map(|c| format!("{a}.{b}.{c}")),
        _ => None,
    };
    next.filter(|v| version_ok(v))
        .ok_or_else(|| invalid("version", "the patch number cannot be raised"))
}

/// S06 §2.8: rewrites the user preset `id` with the patch number of `version` raised by 1. A LUT stays
/// where it is; `p.lut` must name one that is installed.
pub fn update(lib: &Library, id: &str, p: Preset) -> Result<(), PresetError> {
    if presets::builtin_ids().contains(id) {
        return Err(PresetError::Builtin);
    }
    let _inv = Invalidate;
    let _g = write_lock();
    let unknown = || PresetError::Unknown { id: id.to_string() };
    let path = user_json(id).filter(|f| f.is_file()).ok_or_else(unknown)?;
    let mut stored = None;
    if let Ok(text) = std::fs::read_to_string(&path) {
        match parse(&text) {
            // A file of a newer rawflow is never modified.
            Err(e @ PresetError::Newer { .. }) => return Err(e),
            Ok(s) => stored = Some(s.version),
            Err(_) => {}
        }
    }
    if p.id != id {
        return Err(invalid("id", "must be the id of the preset being updated"));
    }
    let mut q = p;
    // The patch number of the stored version is raised, not the caller's.
    q.version = bump_patch(stored.as_deref().unwrap_or(&q.version))?;
    validate(&q)?;
    if let Some(l) = &q.lut {
        if !user_dir().join(&l.file).is_file() {
            return Err(invalid("lut.file", "no such LUT is installed"));
        }
    }
    raise(lib, id, false)?;
    write_whole(&path, to_canonical_json(&q).as_bytes())?;
    Ok(())
}

/// The LUT file `file` is referenced by an installed preset other than `id`.
fn lut_in_use(id: &str, file: &str) -> bool {
    read_user_folder().iter().any(|f| match &f.kind {
        UserKind::Ok(p) => p.id != id && matches!(&p.lut, Some(l) if l.file == file),
        _ => false,
    })
}

/// Removes the JSON `path` of preset `id` (when it is there), then its LUT unless another installed
/// preset uses it. With the JSON already gone the LUT is the default `luts/<id>.cube`.
fn remove_files(id: &str, path: &Path) -> Result<(), PresetError> {
    let lut = match std::fs::read_to_string(path) {
        Ok(t) => parse(&t).ok().and_then(|p| p.lut).map(|l| l.file),
        Err(_) => Some(format!("luts/{id}.cube")),
    };
    let gone = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
        _ => Ok(()),
    };
    gone(std::fs::remove_file(path))?;
    crate::failpoint!("delete.after_json");
    if let Some(file) = lut.filter(|f| !lut_in_use(id, f)) {
        gone(std::fs::remove_file(user_dir().join(file)))?;
    }
    Ok(())
}

/// S06 §2.8: the tombstone row first (with the one raise of `preset_revs`), then the JSON, then its LUT
/// unless another installed preset references it.
pub fn delete(lib: &Library, id: &str) -> Result<(), PresetError> {
    if presets::builtin_ids().contains(id) {
        return Err(PresetError::Builtin);
    }
    let _inv = Invalidate;
    let _g = write_lock();
    let path = user_json(id)
        .filter(|f| f.is_file())
        .ok_or_else(|| PresetError::Unknown { id: id.to_string() })?;
    raise(lib, id, true)?;
    crate::failpoint!("delete.after_tombstone");
    remove_files(id, &path)?;
    Ok(())
}

/// S06 §2.8, plan entry 119: a `deleted` tombstone of this device whose `(rev, device)` equals or wins
/// over this device's `preset_revs` pair, with the file still present, finishes its removal. Touches no
/// file when there is no such tombstone.
pub fn finish_deletes(lib: &Library) -> Result<(), PresetError> {
    let me = lib.device_id().to_string();
    let keys: Vec<String> = lib.with(|c| {
        Ok(c.prepare(
            "SELECT key FROM tombstones WHERE kind = 'preset' AND deleted = 1 AND device = ?1",
        )?
        .query_map([&me], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
    })?;
    if keys.is_empty() {
        return Ok(());
    }
    let _inv = Invalidate;
    let _g = write_lock();
    for key in keys {
        let Some(path) = user_json(&key) else {
            continue;
        };
        let cube = user_dir().join(format!("luts/{key}.cube"));
        if !path.exists() && !cube.exists() {
            continue;
        }
        // Decided inside a write transaction, so no `preset_revs` raise of another process comes between
        // the read and the removal.
        lib.with(|c| {
            let tx = crate::library::write_tx(c)?;
            let tomb: Option<(i64, String)> = tx
                .query_row(
                    "SELECT rev, device FROM tombstones
                     WHERE kind = 'preset' AND key = ?1 AND deleted = 1 AND device = ?2",
                    params![key, me],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let mine: (i64, String) = tx
                .query_row(
                    "SELECT rev, device FROM preset_revs WHERE id = ?1",
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .unwrap_or((0, String::new()));
            if tomb.is_some_and(|t| t >= mine) {
                remove_files(&key, &path).map_err(crate::library::io_err)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

// ---------- sync losers (S06 §2.17) ----------

/// The id and name of a sync-loser preset (S06 §2.17): the first 55 bytes of `id`, `-` and 8 hex; `name`
/// cut so that with ` (from <device name cut to 20 characters>)` the whole is at most 60 characters.
/// The 8 hex are the first of the BLAKE3 of the loser's canonical JSON (S07 §2.6), so every device
/// derives the same identity.
pub fn loser_identity(p: &Preset, device_name: &str) -> (String, String) {
    let (id, name) = (p.id.as_str(), p.name.as_str());
    let hex: String = blake3::hash(to_canonical_json(p).as_bytes())
        .to_hex()
        .chars()
        .take(8)
        .collect();
    let stem = id.get(..55).unwrap_or(id);
    let device: String = device_name.chars().take(20).collect();
    let suffix = format!(" (from {device})");
    let room = 60usize.saturating_sub(suffix.chars().count());
    let cut: String = name.chars().take(room).collect();
    (format!("{stem}-{hex}"), format!("{cut}{suffix}"))
}

// ---------- save as preset (S06 §2.7) ----------

const LIGHT: [&str; 7] = [
    "exposure_ev",
    "contrast",
    "skew",
    "highlights",
    "shadows",
    "whites",
    "blacks",
];
const COLOUR: [&str; 5] = ["saturation", "vibrance", "hsl", "split_tone", "monochrome"];

/// The fields of the op `kind` of `ops` as JSON.
fn op_inner(ops: &[Op], kind: &str) -> Option<Value> {
    ops.iter().find_map(|o| {
        serde_json::to_value(o)
            .ok()
            .and_then(|v| v.get(kind).cloned())
    })
}

/// `v` cut to the fields named in `keys`.
fn only(v: Option<Value>, keys: &[&str]) -> Option<Value> {
    let Some(Value::Object(m)) = v else {
        return None;
    };
    let kept: Map<String, Value> = m
        .into_iter()
        .filter(|(k, _)| keys.contains(&k.as_str()))
        .collect();
    (!kept.is_empty()).then_some(Value::Object(kept))
}

/// `preset × strength + photo` (S01 §3.3) over two JSON objects of one op, `path` naming the place
/// (`basic.hsl.red`), each result clamped to its S01 range. The fields S01 §3.3 lists are not scaled.
fn blend(path: &str, p: Option<&Value>, q: Option<&Value>, s: f64) -> Option<Value> {
    if p.is_some_and(Value::is_object) || q.is_some_and(Value::is_object) {
        let (pm, qm) = (p.and_then(Value::as_object), q.and_then(Value::as_object));
        let keys: BTreeSet<&String> = pm
            .iter()
            .flat_map(|m| m.keys())
            .chain(qm.iter().flat_map(|m| m.keys()))
            .collect();
        let mut out = Map::new();
        for k in keys {
            let (pv, qv) = (pm.and_then(|m| m.get(k)), qm.and_then(|m| m.get(k)));
            let v = if path == "basic.split_tone" && k.ends_with("_hue") {
                // The photo's hue when the photo's matching saturation is not 0, else the preset's.
                let sat = k.replace("_hue", "_sat");
                let photo_sat = qm
                    .and_then(|m| m.get(&sat))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if photo_sat != 0.0 {
                    qv.or(pv).cloned()
                } else {
                    pv.cloned()
                }
            } else {
                blend(&format!("{path}.{k}"), pv, qv, s)
            };
            if let Some(v) = v {
                out.insert(k.clone(), v);
            }
        }
        return (!out.is_empty()).then_some(Value::Object(out));
    }
    if matches!(p, Some(Value::Bool(_))) || matches!(q, Some(Value::Bool(_))) {
        let on = |v: Option<&Value>| v.and_then(Value::as_bool).unwrap_or(false);
        // SPEC-GAP: `monochrome` is `max(photo, preset × clamp(strength, 0, 1))` (S01 §3.3), a fraction,
        // but a preset holds a bool: the preset's counts from a strength of 0.5.
        return Some(Value::Bool(on(q) || (on(p) && s >= 0.5)));
    }
    let (pn, qn) = (p.and_then(Value::as_f64), q.and_then(Value::as_f64));
    if pn.is_none() && qn.is_none() {
        return None;
    }
    let v = if matches!(
        path,
        "detail.sharpen.radius"
            | "detail.sharpen.masking"
            | "detail.nr.detail"
            | "effects.grain.size"
    ) {
        qn.or(pn).unwrap_or(0.0)
    } else {
        pn.unwrap_or(0.0) * s + qn.unwrap_or(0.0)
    };
    let (lo, hi) = edit::range(path);
    Some(json!(v.clamp(lo, hi)))
}

type Points = Vec<[f64; 2]>;

/// `x` through the 1024-entry table of a curve, interpolated linearly (S02 §3.7).
fn lookup(table: &[f32], x: f64) -> f64 {
    let at = x.clamp(0.0, 1.0) * (crate::render::CURVE_N - 1) as f64;
    let i = at as usize;
    let a = f64::from(table.get(i).copied().unwrap_or(0.0));
    let b = table
        .get((i + 1).min(crate::render::CURVE_N - 1))
        .map_or(a, |&v| f64::from(v));
    a + (b - a) * (at - i as f64)
}

fn table_of(pts: &[[f64; 2]]) -> Option<Vec<f32>> {
    let f: Vec<[f32; 2]> = pts.iter().map(|&[x, y]| [x as f32, y as f32]).collect();
    crate::render::curve_channel(&f)
}

/// One channel of the saved curve: the blended preset curve `p`, the photo's `q`, or, when neither is
/// the identity, `q` evaluated on `p`'s output at `x = i/15`, every coordinate rounded to 4 decimals.
fn curve_channel(p: Option<&Points>, q: Option<&Points>, k: f64) -> Option<Points> {
    let p: Option<Points> = p.map(|pts| pts.iter().map(|&[x, y]| [x, x + k * (y - x)]).collect());
    let rounded = |pts: Points| -> Points {
        pts.into_iter()
            .map(|[x, y]| [round4(x), round4(y)])
            .collect()
    };
    match (
        p.as_deref().and_then(table_of),
        q.map(|v| v.as_slice()).and_then(table_of),
    ) {
        (Some(tp), Some(tq)) => Some(
            (0..16)
                .map(|i| {
                    let x = f64::from(i) / 15.0;
                    [
                        round4(x),
                        round4(lookup(&tq, lookup(&tp, x)).clamp(0.0, 1.0)),
                    ]
                })
                .collect(),
        ),
        (Some(_), None) => p.map(rounded),
        (None, Some(_)) => q.cloned().map(rounded),
        (None, None) => None,
    }
}

fn curve_of(ops: &[Op]) -> Option<&Curve> {
    ops.iter().find_map(|o| match o {
        Op::Curve(c) => Some(c),
        _ => None,
    })
}

/// The saved `curve` op: per channel, as `curve_channel`.
fn curve_op(src: Option<&Preset>, doc: &EditDoc, light: bool, s: f64) -> Option<Op> {
    let k = s.clamp(0.0, 1.0);
    let pc = src.and_then(|p| curve_of(&p.look.ops));
    let qc = curve_of(&doc.ops).filter(|_| light);
    let ch = |f: fn(&Curve) -> &Option<Points>| {
        curve_channel(
            pc.and_then(|c| f(c).as_ref()),
            qc.and_then(|c| f(c).as_ref()),
            k,
        )
    };
    let c = Curve {
        luma: ch(|c| &c.luma),
        r: ch(|c| &c.r),
        g: ch(|c| &c.g),
        b: ch(|c| &c.b),
    };
    (c != Curve::default()).then_some(Op::Curve(c))
}

/// S06 §2.7: the active photo as a new preset. For each field of a chosen group (S05 §3.2: `light`,
/// `colour`, `detail`, `effects`) the photo's value; with the `preset` group also the look of `source`:
/// `source × strength + photo`, clamped to the S01 range, `normalize` and the LUT (strength `lut.strength ×
/// strength`, at most 1.5) copied, and `source` first in `derived_from`. `wb`, `geometry`, `optics` and
/// `normalize` of the photo are never saved. The id is `slug(name)-<6 hex>`.
pub fn from_edit(
    source: Option<&Preset>,
    doc: &EditDoc,
    name: &str,
    groups: &[Group],
    author: &str,
) -> Preset {
    let has = |g: Group| groups.contains(&g);
    let src = source.filter(|_| has(Group::Preset));
    let s = doc.strength.unwrap_or(1.0);
    let mut photo_basic = Vec::new();
    if has(Group::Light) {
        photo_basic.extend(LIGHT);
    }
    if has(Group::Colour) {
        photo_basic.extend(COLOUR);
    }
    let mut ops = Vec::new();
    for (kind, qv) in [
        ("basic", only(op_inner(&doc.ops, "basic"), &photo_basic)),
        (
            "detail",
            op_inner(&doc.ops, "detail").filter(|_| has(Group::Detail)),
        ),
        (
            "effects",
            op_inner(&doc.ops, "effects").filter(|_| has(Group::Effects)),
        ),
    ] {
        let pv = src.and_then(|p| op_inner(&p.look.ops, kind));
        if let Some(v) = blend(kind, pv.as_ref(), qv.as_ref(), s) {
            let op = serde_json::from_value::<Op>(Value::Object(Map::from_iter([(
                kind.to_string(),
                v,
            )])));
            ops.extend(op);
        }
    }
    ops.extend(curve_op(src, doc, has(Group::Light), s));
    let lut = src.and_then(|p| p.lut.clone()).map(|l| LutRef {
        strength: (l.strength * s).clamp(0.0, 1.5),
        ..l
    });
    let derived_from = src
        .map(|p| {
            std::iter::once(entry_of(p))
                .chain(p.attribution.derived_from.iter().cloned())
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    canonical(&Preset {
        schema: 2,
        id: format!("{}-{}", slug(name), hex6()),
        name: name.to_string(),
        version: "1.0.0".to_string(),
        description: None,
        tags: Vec::new(),
        category: Category::Utility,
        normalize: src.map(|p| p.normalize).unwrap_or_default(),
        look: PresetLook { ops },
        lut,
        attribution: Attribution {
            authors: vec![Author {
                name: author.to_string(),
                role: None,
                links: None,
            }],
            license: Some("CC0-1.0".to_string()),
            notes: None,
            copyright: None,
            trademark_note: None,
            verified_by: None,
            source_commit: None,
            retrieved: None,
            source_url: None,
            license_url: None,
            verified: false,
            derived_from,
        },
    })
}
