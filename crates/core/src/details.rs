// SPDX-License-Identifier: GPL-3.0-or-later
//! The Details panel's text (S10 Edit view): the facts of one original as display-ready label/value pairs.
//! `important` is a fixed list in a fixed order, only the rows that exist; `all` is every other non-empty field
//! of rawler's `Exif` (and `ExifGPS`) for a RAW, plus the file's modified time and its orientation, sorted by
//! label. It is the EXIF of the file as rawler reads it, not the maker note; JPEG, PNG and TIFF give the
//! `important` rows only (what `exif::read` reads). Serial numbers are shown: this is local display, export
//! still strips them.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::EditError;
use crate::exif;
use crate::library::{kind_of, FileKind, Gps, Meta, Ratio};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Detail {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Details {
    pub important: Vec<Detail>,
    pub all: Vec<Detail>,
    /// Labels of the standard `important` rows the file does not record, in their order. Only rows rawflow looks
    /// for in this kind of file: Flash and the like are read from a RAW only, so a JPEG never lists them.
    pub missing: Vec<String>,
}

fn row(label: &str, value: impl Into<String>) -> Detail {
    Detail {
        label: label.to_string(),
        value: value.into(),
    }
}

/// `1.0` → "1", `0.25` → "0.25" (at most 4 decimals).
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn human(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1000.0 || unit == "GB" {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1000.0;
    }
    format!("{n} B")
}

fn ratio(r: Ratio) -> Option<f64> {
    (r.1 != 0).then(|| f64::from(r.0) / f64::from(r.1))
}

/// Degrees, minutes, seconds → decimal degrees; south and west are negative.
fn degrees(v: Option<[Ratio; 3]>, r: Option<&str>, neg: &str) -> Option<f64> {
    let [d, m, s] = v?;
    let deg = ratio(d)? + ratio(m)? / 60.0 + ratio(s)? / 3600.0;
    Some(if r.is_some_and(|r| r.eq_ignore_ascii_case(neg)) {
        -deg
    } else {
        deg
    })
}

fn gps_text(g: &Gps) -> Option<String> {
    let lat = degrees(g.lat, g.lat_ref.as_deref(), "S")?;
    let lon = degrees(g.lon, g.lon_ref.as_deref(), "W")?;
    Some(format!("{lat:.5}, {lon:.5}"))
}

/// "2026-03-05 10:00:00 UTC" (the civil date of a Unix time).
fn utc(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn orientation_text(o: u16) -> &'static str {
    match o {
        2 => "Mirror horizontal",
        3 => "Rotate 180",
        4 => "Mirror vertical",
        5 => "Mirror horizontal and rotate 270 CW",
        6 => "Rotate 90 CW",
        7 => "Mirror horizontal and rotate 90 CW",
        8 => "Rotate 270 CW",
        _ => "Horizontal (normal)",
    }
}

/// The standard EXIF words of a coded field, by its rawler field name.
fn code(key: &str, v: u64) -> Option<String> {
    let t: &[(u64, &str)] = match key {
        "metering_mode" => &[
            (0, "Unknown"),
            (1, "Average"),
            (2, "Center-weighted average"),
            (3, "Spot"),
            (4, "Multi-spot"),
            (5, "Pattern"),
            (6, "Partial"),
            (255, "Other"),
        ],
        "exposure_program" => &[
            (0, "Not defined"),
            (1, "Manual"),
            (2, "Program AE"),
            (3, "Aperture priority"),
            (4, "Shutter priority"),
            (5, "Creative"),
            (6, "Action"),
            (7, "Portrait"),
            (8, "Landscape"),
        ],
        "white_balance" => &[(0, "Auto"), (1, "Manual")],
        "color_space" => &[(1, "sRGB"), (2, "Adobe RGB"), (65535, "Uncalibrated")],
        "light_source" => &[
            (0, "Unknown"),
            (1, "Daylight"),
            (2, "Fluorescent"),
            (3, "Tungsten"),
            (4, "Flash"),
            (9, "Fine weather"),
            (10, "Cloudy"),
            (11, "Shade"),
            (12, "Daylight fluorescent"),
            (13, "Day white fluorescent"),
            (14, "Cool white fluorescent"),
            (15, "White fluorescent"),
            (17, "Standard light A"),
            (18, "Standard light B"),
            (19, "Standard light C"),
            (20, "D55"),
            (21, "D65"),
            (22, "D75"),
            (23, "D50"),
            (24, "ISO studio tungsten"),
            (255, "Other"),
        ],
        "flash" => return Some(flash_text(v)),
        _ => return None,
    };
    t.iter()
        .find(|(n, _)| *n == v)
        .map(|(_, s)| (*s).to_string())
}

/// The EXIF `Flash` bit field in words.
fn flash_text(v: u64) -> String {
    let mut parts = vec![if v & 1 == 1 { "Fired" } else { "Did not fire" }];
    match v >> 1 & 3 {
        2 => parts.push("no strobe return"),
        3 => parts.push("strobe return detected"),
        _ => {}
    }
    match v >> 3 & 3 {
        1 => parts.push("compulsory"),
        2 => parts.push("suppressed"),
        3 => parts.push("auto"),
        _ => {}
    }
    if v >> 5 & 1 == 1 {
        parts.push("no flash function");
    }
    if v >> 6 & 1 == 1 {
        parts.push("red-eye reduction");
    }
    parts.join(", ")
}

/// A rawler rational serialises as `{n, d}`.
fn is_ratio(o: &serde_json::Map<String, Value>) -> bool {
    o.len() == 2
        && o.get("n").is_some_and(Value::is_number)
        && o.get("d").is_some_and(Value::is_number)
}

/// A field as display text; None for an empty one. Rationals are decimals, coded fields are words.
fn text(key: &str, v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(if *b { "Yes" } else { "No" }.to_string()),
        Value::Number(n) => n
            .as_u64()
            .and_then(|u| code(key, u))
            .or_else(|| n.as_i64().map(|i| i.to_string()))
            .or_else(|| n.as_u64().map(|u| u.to_string()))
            .or_else(|| n.as_f64().map(num)),
        Value::String(s) => {
            let t = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
            // rawler writes Rational / SRational as "n/d"
            let ratio = t.split_once('/').and_then(|(n, d)| {
                let (n, d) = (n.trim().parse::<f64>().ok()?, d.trim().parse::<f64>().ok()?);
                (d != 0.0).then(|| num(n / d))
            });
            ratio.or_else(|| (!t.is_empty()).then(|| t.to_string()))
        }
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().filter_map(|x| text(key, x)).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        Value::Object(o) if is_ratio(o) => {
            let n = o.get("n").and_then(Value::as_f64)?;
            let d = o.get("d").and_then(Value::as_f64)?;
            (d != 0.0).then(|| num(n / d))
        }
        Value::Object(_) => Some(v.to_string()),
    }
}

/// "metering_mode" → "Metering Mode".
fn label(key: &str) -> String {
    key.split('_')
        .map(|w| match w {
            "iso" | "gps" | "id" | "wb" | "dng" => w.to_uppercase(),
            _ => {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// Fields of rawler's `Exif` that the `important` rows already show (from `Meta`).
const SHOWN: [&str; 9] = [
    "exposure_time",
    "fnumber",
    "focal_length",
    "iso_speed_ratings",
    "iso_speed",
    "date_time_original",
    "lens_model",
    "orientation",
    "offset_time_original",
];

/// `important` rows read from rawler's `Exif`: label and the field names it may have.
const FROM_EXIF: [(&str, &[&str]); 5] = [
    ("Exposure bias", &["exposure_bias", "exposure_bias_value"]),
    ("Flash", &["flash"]),
    ("Metering", &["metering_mode"]),
    ("Exposure program", &["exposure_program"]),
    ("White balance", &["white_balance"]),
];

/// The other standard rows a file may lack, in their `important` order: `FROM_EXIF` comes after them, "GPS" last.
const FROM_META: [&str; 8] = [
    "Dimensions",
    "Captured",
    "Camera",
    "Lens",
    "Focal length",
    "Aperture",
    "Shutter",
    "ISO",
];

/// The standard labels without a row in `important`; `raw_read` = rawler's `Exif` was read.
fn missing(important: &[Detail], raw_read: bool) -> Vec<String> {
    let from_exif = FROM_EXIF.iter().map(|(l, _)| *l).filter(|_| raw_read);
    FROM_META
        .into_iter()
        .chain(from_exif)
        .chain(["GPS"])
        .filter(|l| important.iter().all(|d| d.label != *l))
        .map(str::to_string)
        .collect()
}

/// rawler's `Exif` of the RAW at `path` as JSON; None when it cannot be read.
fn raw_exif(path: &Path) -> Option<Value> {
    std::panic::catch_unwind(|| {
        use rawler::decoders::RawDecodeParams;
        let src = rawler::rawsource::RawSource::new(path).ok()?;
        let dec = rawler::get_decoder(&src).ok()?;
        let md = dec.raw_metadata(&src, &RawDecodeParams::default()).ok()?;
        serde_json::to_value(&md.exif).ok()
    })
    .ok()
    .flatten()
}

fn walk(key: &str, v: &Value, out: &mut Vec<Detail>) {
    match v {
        Value::Object(o) if !is_ratio(o) => {
            for (k, c) in o {
                walk(k, c, out);
            }
        }
        _ => {
            if let Some(value) = text(key, v) {
                out.push(row(&label(key), value));
            }
        }
    }
}

fn important(
    path: &Path,
    kind: FileKind,
    meta: &Meta,
    hash: Option<&str>,
    exif: &Value,
) -> (Vec<Detail>, Vec<String>) {
    let mut v = Vec::new();
    if let Some(n) = path.file_name() {
        v.push(row("File name", n.to_string_lossy()));
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default();
    let kind = match kind {
        FileKind::Raw => "RAW",
        FileKind::Jpeg => "JPEG",
        FileKind::Png => "PNG",
        FileKind::Tiff => "TIFF",
    };
    v.push(row("Format", format!("{kind} ({ext})")));
    if meta.width > 0 && meta.height > 0 {
        let mp = f64::from(meta.width) * f64::from(meta.height) / 1e6;
        v.push(row(
            "Dimensions",
            format!("{} × {}, {mp:.1} MP", meta.width, meta.height),
        ));
    }
    if let Ok(m) = std::fs::metadata(path) {
        v.push(row("File size", human(m.len())));
    }
    if let Some(t) = &meta.captured_at {
        let off = meta.offset_time_original.as_deref().unwrap_or("");
        v.push(row(
            "Captured",
            format!("{} {off}", t.replace('T', " ")).trim_end(),
        ));
    }
    let camera = match (meta.make.as_deref(), meta.model.as_deref()) {
        (Some(mk), Some(md)) if md.starts_with(mk) => Some(md.to_string()),
        (Some(mk), Some(md)) => Some(format!("{mk} {md}")),
        _ => meta.camera.clone(),
    };
    if let Some(c) = camera {
        v.push(row("Camera", c));
    }
    if let Some(l) = &meta.lens {
        v.push(row("Lens", l.as_str()));
    }
    if let Some(f) = meta.focal_mm {
        v.push(row("Focal length", format!("{} mm", num(f))));
    }
    if let Some(a) = meta.aperture {
        v.push(row("Aperture", format!("f/{}", num(a))));
    }
    if let Some(s) = meta.shutter_s.filter(|s| *s > 0.0) {
        let t = if s >= 1.0 {
            format!("{} s", num(s))
        } else {
            format!("1/{} s", (1.0 / s).round())
        };
        v.push(row("Shutter", t));
    }
    if let Some(i) = meta.iso {
        v.push(row("ISO", i.to_string()));
    }
    let mut used = Vec::new();
    for (name, keys) in FROM_EXIF {
        used.extend(keys.iter().map(|k| (*k).to_string()));
        let Some((k, t)) = keys
            .iter()
            .find_map(|k| exif.get(*k).and_then(|x| text(k, x)).map(|t| (*k, t)))
        else {
            continue;
        };
        let t = match t.parse::<f64>() {
            Ok(b) if k.starts_with("exposure_bias") => {
                if b == 0.0 {
                    "0 EV".to_string()
                } else {
                    format!("{b:+.1} EV")
                }
            }
            _ => t,
        };
        v.push(row(name, t));
    }
    if let Some(g) = meta.gps.as_ref().and_then(gps_text) {
        v.push(row("GPS", g));
    }
    v.push(row("Path", path.to_string_lossy()));
    if let Some(h) = hash {
        v.push(row("Hash", h));
    }
    (v, used)
}

/// The details of the original at `path`; `hash` (the library's BLAKE3 of it, when it has one) is shown as given.
/// A path that is missing or cannot be read is `E_FILE_UNREADABLE`; an extension outside S04 item 1 is
/// `E_FORMAT_UNSUPPORTED` (as `exif::read`).
pub fn details(path: &Path, hash: Option<&str>) -> Result<Details, EditError> {
    let meta = exif::read(path)?;
    let kind = kind_of(path).unwrap_or(FileKind::Raw);
    let exif = if kind == FileKind::Raw {
        raw_exif(path).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let (important, used) = important(path, kind, &meta, hash, &exif);
    let mut all = Vec::new();
    if let Value::Object(o) = &exif {
        for (k, v) in o {
            if !SHOWN.contains(&k.as_str()) && !used.contains(k) {
                walk(k, v, &mut all);
            }
        }
    }
    all.push(row("Orientation", orientation_text(meta.orientation)));
    if let Some(t) = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
    {
        all.push(row("File Modified", utc(t.as_secs())));
    }
    all.retain(|d| {
        !important
            .iter()
            .any(|i| i.label.eq_ignore_ascii_case(&d.label))
    });
    all.sort_by(|a, b| a.label.cmp(&b.label));
    all.dedup_by(|a, b| a.label == b.label);
    Ok(Details {
        missing: missing(&important, exif.is_object()),
        important,
        all,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s04_a65_missing_lists_what_was_looked_for() {
        let have = [
            row("Camera", "X"),
            row("Flash", "Fired"),
            row("GPS", "1, 2"),
        ];
        let raw = missing(&have, true);
        assert_eq!(raw.first().map(String::as_str), Some("Dimensions"));
        assert!(raw.iter().any(|l| l == "Metering"));
        assert!(["Camera", "Flash", "GPS"]
            .iter()
            .all(|l| !raw.iter().any(|m| m == l)));
        assert!(!missing(&have, false).iter().any(|l| l == "Metering"));
    }

    #[test]
    fn rational_strings_become_decimals() {
        let t = |s: &str| text("exposure_bias", &Value::String(s.to_string()));
        assert_eq!(t("-1/3").as_deref(), Some("-0.3333"));
        assert_eq!(t("1/0").as_deref(), Some("1/0"));
        assert_eq!(t("2020/01/02").as_deref(), Some("2020/01/02"));
    }
}
