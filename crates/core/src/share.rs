// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharing a preset (spec S06 §2 items 10–13, §3.5, §4): a `.rawflowpreset` file (JSON, or a zip with
//! a LUT), a text code `RF1.…` or `RF2.…`, a QR code, the credit view and the path-level import and export. Every
//! `from_*` reads data only: nothing is installed and nothing is executed.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::EditError;
use crate::library::Library;
use crate::lut::Lut;
use crate::preset::{self, Preset, PresetError};
use crate::{presets, shoot};
use base64::Engine;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Cursor, Read};
use std::path::Path;
use std::time::{Duration, Instant};

/// Longest code, in characters, after whitespace is removed (S06 §2.11).
const MAX_CODE: usize = 16_384;
/// Longest raw code input, in characters.
const MAX_RAW_CODE: usize = 32_768;
/// Inflating a code stops here, in bytes.
const MAX_INFLATE: usize = 65_536;
const MAX_ZIP: usize = 8 * 1024 * 1024;
const MAX_CUBE: usize = crate::lut::MAX_BYTES as usize;
const MAX_IMAGE_FILE: usize = 20 * 1024 * 1024;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_QR_CHARS: usize = 2_331;
const MAX_QR_TRIES: usize = 8;
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_MAGIC: &[u8] = b"\xff\xd8\xff";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

fn invalid(path: &str, why: &str) -> PresetError {
    PresetError::Invalid {
        path: path.to_string(),
        why: why.to_string(),
    }
}

fn io(e: impl std::fmt::Display) -> PresetError {
    PresetError::Io {
        cause: e.to_string(),
        why: None,
    }
}

// ---------- types (S06 §3.5) ----------

/// What a file or a QR image holds, in the plain form (S06 §2.10); nothing is installed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Imported {
    pub preset: Preset,
    pub lut: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CreditLink {
    pub label: String,
    pub url: String,
    pub clickable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CreditAuthor {
    pub name: String,
    pub role: Option<String>,
    pub links: Vec<CreditLink>,
}

/// What the import dialog and `presets import` show before anything is installed (S06 §2.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Credit {
    pub name: String,
    pub description: Option<String>,
    pub authors: Vec<CreditAuthor>,
    pub license: Option<String>,
    /// "Verified by rawflow" or "Not verified".
    pub verified: String,
    /// "Based on X by A", "based on Y by B": one string per `derived_from` entry, nearest parent first.
    pub lineage: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ExportKind {
    File,
    QrPng { px: u32 },
}

// ---------- credit (S06 §2.13) ----------

/// A link is clickable when it is a URL with the scheme `http` or `https` (ASCII case-insensitive), no
/// whitespace or control character anywhere (so none leading), `//` after the scheme and a non-empty host.
fn clickable(url: &str) -> bool {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return false;
    }
    let Some(auth) = rest.strip_prefix("//") else {
        return false;
    };
    let end = auth.find(['/', '?', '#']).unwrap_or(auth.len());
    let authority = auth.get(..end).unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map_or("", |(h, _)| h),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    !host.is_empty()
}

/// The credit view of `p`. "Verified by rawflow" only when `verified` is true and `p.id` is a built-in id.
pub fn credit(p: &Preset) -> Credit {
    let verified = p.attribution.verified && presets::builtin_ids().contains(&p.id);
    let authors = p
        .attribution
        .authors
        .iter()
        .map(|a| CreditAuthor {
            name: a.name.clone(),
            role: a.role.clone(),
            links: a.links.iter().flatten().filter_map(link_of).collect(),
        })
        .collect();
    let lineage = p
        .attribution
        .derived_from
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let lead = if i == 0 { "Based on" } else { "based on" };
            let name = if d.name.is_empty() { &d.id } else { &d.name };
            if d.authors.is_empty() {
                format!("{lead} {name}")
            } else {
                format!("{lead} {name} by {}", d.authors.join(", "))
            }
        })
        .collect();
    Credit {
        name: p.name.clone(),
        description: p.description.clone(),
        authors,
        license: p.attribution.license.clone(),
        verified: if verified {
            "Verified by rawflow"
        } else {
            "Not verified"
        }
        .to_string(),
        lineage,
    }
}

/// A link with a value; a null one (unverified) has nothing to show.
fn link_of((label, url): (&String, &Option<String>)) -> Option<CreditLink> {
    url.as_ref().map(|u| CreditLink {
        label: label.clone(),
        url: u.clone(),
        clickable: clickable(u),
    })
}

/// Passes the URL of `credit.authors[author].links[link]` to `open`; an index out of range or a link that
/// is not clickable is `E_ARG`. `clickable` is checked again here, not taken on trust.
pub fn open_link(
    credit: &Credit,
    author: usize,
    link: usize,
    open: impl FnOnce(&str),
) -> Result<(), PresetError> {
    let found = credit
        .authors
        .get(author)
        .and_then(|a| a.links.get(link))
        .filter(|l| l.clickable && clickable(&l.url));
    match found {
        Some(l) => {
            open(&l.url);
            Ok(())
        }
        None => Err(PresetError::Library(EditError::Arg {
            name: "link".to_string(),
            why: "no such link, or it cannot be opened".to_string(),
        })),
    }
}

// ---------- the plain form ----------

/// `p` as it is shared: `verified` false, no `verified_by`, and with a LUT `lut.file` = `<id>.cube`.
fn plain(p: &Preset) -> Preset {
    let mut q = p.clone();
    q.attribution.verified = false;
    q.attribution.verified_by = None;
    let file = format!("{}.cube", q.id);
    if let Some(l) = &mut q.lut {
        l.file = file;
    }
    q
}

/// A preset that was read: the plain form of an import (`parse` already made `verified` false).
fn plain_import(mut p: Preset) -> Preset {
    p.attribution.verified_by = None;
    if p.lut.is_some() {
        let file = format!("{}.cube", p.id);
        if let Some(l) = &mut p.lut {
            l.file = file;
        }
    }
    p
}

/// A LUT given with a preset matches its `lut`, fits 5 MiB and reads as a `.cube` of size 65 or less.
fn check_lut(p: &Preset, lut: Option<&[u8]>) -> Result<(), PresetError> {
    match (&p.lut, lut) {
        (None, None) => Ok(()),
        (Some(_), None) => Err(invalid("lut", "the preset names a LUT but none was given")),
        (None, Some(_)) => Err(invalid("lut", "a LUT was given but the preset names none")),
        (Some(_), Some(b)) => {
            if b.len() > MAX_CUBE {
                return Err(invalid("lut", "over 5 MiB"));
            }
            let text =
                std::str::from_utf8(b).map_err(|_| invalid("lut", "not a .cube text file"))?;
            Lut::parse(text).map(|_| ()).map_err(|e| invalid("lut", &e))
        }
    }
}

// ---------- inflate ----------

enum Inflated {
    /// The stream ended after `used` input bytes.
    Done { out: Vec<u8>, used: usize },
    /// More than `cap` bytes would come out.
    Over,
    /// Not one complete DEFLATE stream.
    Bad,
}

/// Raw DEFLATE of `input`, stopping at `cap` output bytes.
fn inflate(input: &[u8], cap: usize) -> Inflated {
    use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
    use miniz_oxide::inflate::TINFLStatus;
    let mut d = DecompressorOxide::new();
    let mut out = vec![0u8; cap];
    let (status, used, written) = decompress(
        &mut d,
        input,
        &mut out,
        0,
        inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    match status {
        TINFLStatus::Done => {
            out.truncate(written);
            Inflated::Done { out, used }
        }
        TINFLStatus::HasMoreOutput => Inflated::Over,
        _ => Inflated::Bad,
    }
}

// ---------- code (S06 §2.11) ----------

/// `p` as a text code; a preset with a LUT is `E_SHARE_LUT`. `RF1.…` holds schema 2 and `RF2.…` schema 3: a build
/// that reads only schema 2 calls anything else in an `RF1.` damaged, but an `RF2.` made by a newer rawflow.
pub fn to_code(p: &Preset) -> Result<String, PresetError> {
    if p.lut.is_some() {
        return Err(PresetError::ShareLut);
    }
    preset::validate(p)?;
    let json = preset::to_canonical_json(&plain(p));
    let mut body = miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 6);
    body.extend_from_slice(&crc32fast::hash(json.as_bytes()).to_be_bytes());
    let n = if preset::schema_of(&p.look.ops) > 2 {
        2
    } else {
        1
    };
    let code = format!("RF{n}.{}", B64.encode(body));
    if code.len() > MAX_CODE {
        return Err(PresetError::ShareTooLarge);
    }
    Ok(code)
}

/// The preset in a code, steps (a)–(g) of S06 §2.11 in order. Installs nothing.
pub fn from_code(s: &str) -> Result<Preset, PresetError> {
    let corrupt = || PresetError::ShareCorrupt;
    // (a), (b), (c)
    if s.chars().count() > MAX_RAW_CODE {
        return Err(PresetError::ShareTooLarge);
    }
    let t: String = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect();
    if t.chars().count() > MAX_CODE {
        return Err(PresetError::ShareTooLarge);
    }
    // (d)
    let rest = t.strip_prefix("RF").ok_or_else(corrupt)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (num, after) = rest.split_at_checked(digits).ok_or_else(corrupt)?;
    let body = after.strip_prefix('.').ok_or_else(corrupt)?;
    if !(1..=4).contains(&digits) || num.starts_with('0') {
        return Err(corrupt());
    }
    match num.parse::<u32>().map_err(|_| corrupt())? {
        1 | 2 => {}
        _ => return Err(PresetError::ShareNewer),
    }
    // (e)
    let bytes = B64.decode(body).map_err(|_| corrupt())?;
    // (f)
    if bytes.len() < 5 {
        return Err(corrupt());
    }
    let (stream, crc) = bytes
        .split_at_checked(bytes.len() - 4)
        .ok_or_else(corrupt)?;
    let json = match inflate(stream, MAX_INFLATE) {
        Inflated::Done { out, used } if used == stream.len() => out,
        Inflated::Over => return Err(PresetError::ShareTooLarge),
        _ => return Err(corrupt()),
    };
    if crc != crc32fast::hash(&json).to_be_bytes().as_slice() {
        return Err(corrupt());
    }
    // (g)
    let v: Value = serde_json::from_slice(&json).map_err(|_| corrupt())?;
    // Schema 1 is never written to a code; above 3 is `parse`'s to name.
    if !matches!(v.get("schema").and_then(Value::as_u64), Some(2..)) || v.get("lut").is_some() {
        return Err(corrupt());
    }
    let text = std::str::from_utf8(&json).map_err(|_| corrupt())?;
    Ok(plain_import(preset::parse(text)?))
}

// ---------- file (S06 §2.10) ----------

/// The `.rawflowpreset` file of `p`: its JSON, or with a LUT a zip of `preset.json` and `<id>.cube`.
pub fn to_file(p: &Preset, lut: Option<&[u8]>) -> Result<Vec<u8>, PresetError> {
    preset::validate(p)?;
    check_lut(p, lut)?;
    let json = preset::to_canonical_json(&plain(p));
    if json.len() > preset::MAX_BYTES {
        return Err(PresetError::ShareTooLarge);
    }
    let Some(cube) = lut else {
        return Ok(json.into_bytes());
    };
    let name = format!("{}.cube", p.id);
    let zip = write_zip(&[("preset.json", json.as_bytes()), (&name, cube)])?;
    if zip.len() > MAX_ZIP {
        return Err(PresetError::ShareTooLarge);
    }
    Ok(zip)
}

/// The preset (and LUT) in a file, in the plain form. Installs nothing.
pub fn from_file(bytes: &[u8]) -> Result<Imported, PresetError> {
    if bytes.starts_with(b"PK\x03\x04") {
        return from_zip(bytes);
    }
    if bytes.len() > preset::MAX_BYTES {
        return Err(PresetError::ShareTooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("$", "not JSON"))?;
    let p = preset::parse(text)?;
    if p.lut.is_some() {
        return Err(invalid("lut", "a preset with a LUT is shared as a zip"));
    }
    Ok(Imported {
        preset: plain_import(p),
        lut: None,
    })
}

fn from_zip(bytes: &[u8]) -> Result<Imported, PresetError> {
    let (json, cube_name, cube) = read_zip(bytes)?;
    let text = std::str::from_utf8(&json).map_err(|_| invalid("$", "not JSON"))?;
    // The named LUT is compared before any other rule, so a bad name is an archive fault.
    let lut_file = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.get("lut")?.get("file")?.as_str().map(str::to_string));
    let named = lut_file
        .as_deref()
        .map(|f| f.strip_prefix("luts/").unwrap_or(f));
    if named != Some(cube_name.as_str()) {
        return Err(PresetError::ShareArchive);
    }
    let p = preset::parse(text)?;
    check_lut(&p, Some(&cube))?;
    Ok(Imported {
        preset: plain_import(p),
        lut: Some(cube),
    })
}

// ---------- zip (plan entry 115) ----------

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;
const DOS_DATE: u16 = 0x0021;

fn rd16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    <[u8; 2]>::try_from(s).ok().map(u16::from_le_bytes)
}

fn rd32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    <[u8; 4]>::try_from(s).ok().map(u32::from_le_bytes)
}

fn rd32u(b: &[u8], at: usize) -> Option<usize> {
    rd32(b, at).and_then(|v| usize::try_from(v).ok())
}

fn rd16u(b: &[u8], at: usize) -> Option<usize> {
    rd16(b, at).map(usize::from)
}

/// A zip of `entries` (name, bytes), each deflated when that is smaller.
fn write_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, PresetError> {
    let too_large = || PresetError::ShareTooLarge;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let (method, stored): (u16, &[u8]) = if packed.len() < data.len() {
            (8, &packed)
        } else {
            (0, data)
        };
        let crc = crc32fast::hash(data);
        let csize = u32::try_from(stored.len()).map_err(|_| too_large())?;
        let usize_ = u32::try_from(data.len()).map_err(|_| too_large())?;
        let nlen = u16::try_from(name.len()).map_err(|_| too_large())?;
        let offset = u32::try_from(out.len()).map_err(|_| too_large())?;
        // local header
        out.extend_from_slice(&LOCAL_SIG.to_le_bytes());
        for v in [20u16, 0, method, 0, DOS_DATE] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, csize, usize_] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(stored);
        // central directory entry
        central.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
        for v in [20u16, 20, 0, method, 0, DOS_DATE] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, csize, usize_] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [nlen, 0, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).map_err(|_| too_large())?;
    let cd_size = u32::try_from(central.len()).map_err(|_| too_large())?;
    let count = u16::try_from(entries.len()).map_err(|_| too_large())?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&END_SIG.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// `.cube` named `[a-z0-9-]+\.cube`.
fn plain_cube_name(name: &str) -> bool {
    name.strip_suffix(".cube").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

struct Entry {
    name: String,
    method: u16,
    crc: u32,
    csize: usize,
    size: usize,
    local: usize,
}

/// The entries of a central directory that holds exactly two, checked against the rules of S06 §2.10.
fn read_directory(b: &[u8]) -> Option<Vec<Entry>> {
    // The end record: the last 22-byte record whose comment runs to the end of the file.
    let last = b.len().checked_sub(22)?;
    let end = (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&at| rd32(b, at) == Some(END_SIG) && rd16u(b, at + 20) == Some(last - at))?;
    let (disk, cd_disk, here, total) = (
        rd16(b, end + 4)?,
        rd16(b, end + 6)?,
        rd16(b, end + 8)?,
        rd16(b, end + 10)?,
    );
    let (cd_size, cd_off) = (rd32u(b, end + 12)?, rd32u(b, end + 16)?);
    // 2 entries; the directory ends where the end record starts, so a zip64 record cannot hide between.
    if disk != 0 || cd_disk != 0 || here != 2 || total != 2 || cd_off.checked_add(cd_size)? != end {
        return None;
    }
    let mut at = cd_off;
    let mut entries = Vec::new();
    for _ in 0..2 {
        if rd32(b, at)? != CENTRAL_SIG {
            return None;
        }
        let flags = rd16(b, at + 8)?;
        let method = rd16(b, at + 10)?;
        let crc = rd32(b, at + 16)?;
        let (csize, size, local) = (rd32(b, at + 20)?, rd32(b, at + 24)?, rd32(b, at + 42)?);
        let (nlen, elen, clen) = (rd16u(b, at + 28)?, rd16u(b, at + 30)?, rd16u(b, at + 32)?);
        let disk_start = rd16(b, at + 34)?;
        let name_at = at + 46;
        let name = std::str::from_utf8(b.get(name_at..name_at + nlen)?).ok()?;
        let extra = b.get(name_at + nlen..name_at + nlen + elen)?;
        at = name_at + nlen + elen + clen;
        // encrypted (bit 0), strong encryption (bit 6), masked headers (bit 13)
        if flags & 0x2041 != 0
            || !matches!(method, 0 | 8)
            || [csize, size, local].contains(&u32::MAX)
            || disk_start != 0
            || has_zip64_extra(extra)?
            || name.is_empty()
            || name.contains(['/', '\\'])
            || name.contains("..")
        {
            return None;
        }
        entries.push(Entry {
            name: name.to_string(),
            method,
            crc,
            csize: usize::try_from(csize).ok()?,
            size: usize::try_from(size).ok()?,
            local: usize::try_from(local).ok()?,
        });
    }
    (at == end).then_some(entries)
}

/// `Some(true)` when an extra field is the zip64 one (id 1); `None` when the fields are malformed.
fn has_zip64_extra(mut extra: &[u8]) -> Option<bool> {
    while !extra.is_empty() {
        let id = rd16(extra, 0)?;
        let len = rd16u(extra, 2)?;
        if id == 1 {
            return Some(true);
        }
        extra = extra.get(4usize.checked_add(len)?..)?;
    }
    Some(false)
}

/// The two files of a zip: (preset JSON, `.cube` name, `.cube` bytes). Any rule broken is `E_SHARE_ARCHIVE`.
fn read_zip(b: &[u8]) -> Result<(Vec<u8>, String, Vec<u8>), PresetError> {
    let bad = || PresetError::ShareArchive;
    if b.len() > MAX_ZIP {
        return Err(bad());
    }
    let entries = read_directory(b).ok_or_else(bad)?;
    let (mut json, mut cube) = (None, None);
    for e in &entries {
        let (slot, limit) = if e.name == "preset.json" {
            (&mut json, preset::MAX_BYTES)
        } else if plain_cube_name(&e.name) {
            (&mut cube, MAX_CUBE)
        } else {
            return Err(bad());
        };
        // A second `preset.json` or a second `.cube` is a duplicate or a third entry.
        if slot.is_some() {
            return Err(bad());
        }
        *slot = Some((e.name.clone(), entry_bytes(b, e, limit).ok_or_else(bad)?));
    }
    match (json, cube) {
        (Some((_, json)), Some((name, cube))) => Ok((json, name, cube)),
        _ => Err(bad()),
    }
}

/// The bytes of `e` after its local header agrees with the directory; at most `limit`, stopping there.
fn entry_bytes(b: &[u8], e: &Entry, limit: usize) -> Option<Vec<u8>> {
    if e.size > limit || rd32(b, e.local)? != LOCAL_SIG {
        return None;
    }
    let at = e.local;
    let flags = rd16(b, at + 6)?;
    let deferred = flags & 8 != 0;
    let sizes_agree = (rd32(b, at + 14)?, rd32(b, at + 18)?, rd32(b, at + 22)?)
        == (
            e.crc,
            u32::try_from(e.csize).ok()?,
            u32::try_from(e.size).ok()?,
        )
        || (deferred && (rd32(b, at + 14)?, rd32(b, at + 18)?, rd32(b, at + 22)?) == (0, 0, 0));
    let (nlen, elen) = (rd16u(b, at + 26)?, rd16u(b, at + 28)?);
    let name = b.get(at + 30..at + 30 + nlen)?;
    if flags & 0x2041 != 0
        || rd16(b, at + 8)? != e.method
        || !sizes_agree
        || name != e.name.as_bytes()
    {
        return None;
    }
    let start = at + 30 + nlen + elen;
    let data = b.get(start..start.checked_add(e.csize)?)?;
    let out = match e.method {
        0 if e.csize == e.size => data.to_vec(),
        8 => match inflate(data, e.size) {
            Inflated::Done { out, used } if used == data.len() && out.len() == e.size => out,
            _ => return None,
        },
        _ => return None,
    };
    (crc32fast::hash(&out) == e.crc).then_some(out)
}

// ---------- QR (S06 §2.12) ----------

/// `s` as a QR code in byte mode, error correction M, in a PNG exactly `px` wide.
pub fn to_qr_png(s: &str, px: u32) -> Result<Vec<u8>, PresetError> {
    use qrcode::{bits::Bits, Color, EcLevel, QrCode, Version};
    if !(256..=2048).contains(&px) {
        return Err(invalid("px", "must be 256 to 2048"));
    }
    if s.len() > MAX_QR_CHARS {
        return Err(PresetError::ShareQrTooLong);
    }
    // The smallest version that holds `s` in byte mode alone.
    let code = (1..=40)
        .find_map(|v| {
            let mut bits = Bits::new(Version::Normal(v));
            bits.push_byte_data(s.as_bytes()).ok()?;
            bits.push_terminator(EcLevel::M).ok()?;
            QrCode::with_bits(bits, EcLevel::M).ok()
        })
        .ok_or(PresetError::ShareQrTooLong)?;
    let n = u32::try_from(code.width()).map_err(|_| PresetError::ShareQrTooLong)?;
    let module = px / (n + 8);
    let margin = (px - module * n) / 2;
    let mut img = image::GrayImage::from_pixel(px, px, image::Luma([255]));
    for (i, c) in code.to_colors().into_iter().enumerate() {
        if c != Color::Dark {
            continue;
        }
        let i = u32::try_from(i).map_err(|_| PresetError::ShareQrTooLong)?;
        let (x0, y0) = (margin + (i % n) * module, margin + (i / n) * module);
        for y in y0..y0 + module {
            for x in x0..x0 + module {
                img.put_pixel(x, y, image::Luma([0]));
            }
        }
    }
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(io)?;
    Ok(png)
}

/// The preset in the first QR code of a PNG or JPEG whose text starts `RF`. Installs nothing.
pub fn from_qr_image(bytes: &[u8]) -> Result<Preset, PresetError> {
    from_qr_image_within(bytes, QR_DEADLINE)
}

/// Test hook: [`from_qr_image`] with its own search limit, for a large image in a slow debug build.
#[doc(hidden)]
pub fn from_qr_image_within(bytes: &[u8], limit: Duration) -> Result<Preset, PresetError> {
    let none = || PresetError::QrNotFound;
    if bytes.len() > MAX_IMAGE_FILE {
        return Err(none());
    }
    let format = if bytes.starts_with(PNG_MAGIC) {
        image::ImageFormat::Png
    } else if bytes.starts_with(JPEG_MAGIC) {
        image::ImageFormat::Jpeg
    } else {
        return Err(none());
    };
    let reader = || image::ImageReader::with_format(Cursor::new(bytes), format);
    // The header first: a huge image is refused before any pixel is decoded.
    let (w, h) = reader().into_dimensions().map_err(|_| none())?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(none());
    }
    let img = reader().decode().map_err(|_| none())?.into_luma8();
    // `rqrr` copies the image for every pair of finder patterns, so a picture full of them runs for
    // minutes: the image stops the search itself at the deadline (see `Deadlined`).
    let texts = read_grids(img, limit).ok_or_else(none)?;
    let first = texts.first().ok_or_else(none)?;
    // The first text that starts `RF`; else the first text read, which the code path refuses or, with
    // leading white space, reads.
    let chosen = texts.iter().find(|t| t.starts_with("RF")).unwrap_or(first);
    from_code(chosen)
}

/// How long one image may be searched for QR codes (S06 §2.12).
pub(crate) const QR_DEADLINE: Duration = Duration::from_secs(5);

/// Ends a QR search that ran past its limit; carried by the unwind, never shown.
struct QrTimeout;

/// The image `rqrr` searches. Every 4096th pixel read and every copy checks the clock, and past the
/// deadline it unwinds out of `rqrr`, so the search itself stops rather than running on unseen.
// ponytail: relies on unwinding; a `panic = "abort"` profile would turn a timeout into an abort.
struct Deadlined {
    img: image::GrayImage,
    until: Instant,
    reads: std::cell::Cell<u32>,
}

impl Deadlined {
    fn check(&self) {
        if Instant::now() > self.until {
            std::panic::resume_unwind(Box::new(QrTimeout));
        }
    }
}

impl Clone for Deadlined {
    fn clone(&self) -> Self {
        self.check();
        Self {
            img: self.img.clone(),
            until: self.until,
            reads: self.reads.clone(),
        }
    }
}

impl image::GenericImageView for Deadlined {
    type Pixel = image::Luma<u8>;
    fn dimensions(&self) -> (u32, u32) {
        self.img.dimensions()
    }
    fn get_pixel(&self, x: u32, y: u32) -> image::Luma<u8> {
        let n = self.reads.get().wrapping_add(1);
        self.reads.set(n);
        if n.is_multiple_of(4096) {
            self.check();
        }
        // `rqrr` reads inside the bounds it was given; outside them reads as white.
        self.img
            .get_pixel_checked(x, y)
            .copied()
            .unwrap_or(image::Luma([255]))
    }
}

impl image::GenericImage for Deadlined {
    fn get_pixel_mut(&mut self, x: u32, y: u32) -> &mut image::Luma<u8> {
        self.img.get_pixel_mut(x, y)
    }
    fn put_pixel(&mut self, x: u32, y: u32, pixel: image::Luma<u8>) {
        self.check();
        if let Some(p) = self.img.get_pixel_mut_checked(x, y) {
            *p = pixel;
        }
    }
    fn blend_pixel(&mut self, x: u32, y: u32, pixel: image::Luma<u8>) {
        self.put_pixel(x, y, pixel);
    }
}

/// The texts of the first `MAX_QR_TRIES` codes in `img` that read, in the decoder's order; `None` when
/// the search ran past `limit` or `rqrr` panicked.
fn read_grids(img: image::GrayImage, limit: Duration) -> Option<Vec<String>> {
    let deadlined = Deadlined {
        img,
        until: Instant::now() + limit,
        reads: std::cell::Cell::new(0),
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut prepared = rqrr::PreparedImage::prepare(deadlined);
        prepared
            .detect_grids()
            .into_iter()
            .take(MAX_QR_TRIES)
            .filter_map(|g| g.decode().ok().map(|(_, text)| text))
            .collect()
    }))
    .ok()
}

// ---------- paths (S06 §3.5, S09 §3.8) ----------

/// Reads a file of at most 20 MiB: a QR image when it starts with the PNG or JPEG magic bytes, else a
/// preset file. Installs nothing.
pub fn import_path(path: impl AsRef<Path>) -> Result<Imported, PresetError> {
    if !std::fs::metadata(path.as_ref()).map_err(io)?.is_file() {
        return Err(io("not a regular file"));
    }
    let f = std::fs::File::open(path.as_ref()).map_err(io)?;
    let mut bytes = Vec::new();
    f.take(MAX_IMAGE_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.starts_with(PNG_MAGIC) || bytes.starts_with(JPEG_MAGIC) {
        return from_qr_image(&bytes).map(|preset| Imported { preset, lut: None });
    }
    from_file(&bytes)
}

/// The installed or built-in preset `id` and its LUT bytes.
fn load_for_export(id: &str) -> Result<(Preset, Option<Vec<u8>>), PresetError> {
    let unknown = || PresetError::Unknown { id: id.to_string() };
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(unknown());
    }
    let (file, builtin) = if presets::builtin_ids().contains(id) {
        let f = presets::preset_files(&presets::presets_dir())
            .into_iter()
            .find(|f| f.file_stem().is_some_and(|s| s == id));
        (f.ok_or_else(unknown)?, true)
    } else {
        (preset::user_dir().join(format!("{id}.json")), false)
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(unknown()),
        Err(e) => return Err(io(e)),
    };
    let p = if builtin {
        preset::parse_builtin(&text)?
    } else {
        preset::parse(&text)?
    };
    let lut = match &p.lut {
        Some(l) => {
            let dir = file.parent().unwrap_or(Path::new("."));
            Some(std::fs::read(dir.join(&l.file)).map_err(io)?)
        }
        None => None,
    };
    Ok((p, lut))
}

fn canonical_or_self(p: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `p` with its nearest existing ancestor canonical (symlinks resolved) and the rest appended as written.
fn canonical_lenient(p: &Path) -> std::path::PathBuf {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(c) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(c, |acc, part| acc.join(part));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                at = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// The target is a file of the library's `paths` or lies inside `<data_dir>`.
fn protected(lib: &Library, target: &Path) -> Result<bool, PresetError> {
    let canon = canonical_lenient(target);
    if canon.starts_with(canonical_or_self(&shoot::data_dir())) {
        return Ok(true);
    }
    let (raw, canon) = (
        target.to_string_lossy().into_owned(),
        canon.to_string_lossy().into_owned(),
    );
    Ok(lib.with(|c| {
        let n: i64 = c.query_row(
            "SELECT COUNT(*) FROM paths WHERE path = ?1 OR path = ?2",
            params![raw, canon],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    })?)
}

/// The file `<path>.<pid>-<n>.tmp` beside `path`, written whole and flushed, then published: with
/// `overwrite` renamed onto `path`, else hard-linked there (which fails when `path` exists, `why` `exists`).
/// A failure leaves no temporary file and `path` as it was.
fn write_whole(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), PresetError> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
    let published = written.and_then(|()| {
        if overwrite {
            std::fs::rename(&tmp, path)
        } else {
            std::fs::hard_link(&tmp, path)
        }
    });
    if !overwrite || published.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    published.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            PresetError::Io {
                cause: format!("{}: exists", path.display()),
                why: Some("exists".to_string()),
            }
        } else {
            io(e)
        }
    })
}

/// Writes preset `id` as a file or a QR PNG at `path`. An existing target is `E_PRESET_IO` with `why`
/// `exists`; with `overwrite` it is replaced unless it is a known original or inside `<data_dir>` (`why`
/// `protected`). The bytes are made first, so an error leaves the target as it was.
pub fn export_path(
    lib: &Library,
    id: &str,
    path: impl AsRef<Path>,
    kind: ExportKind,
    overwrite: bool,
) -> Result<(), PresetError> {
    let path = path.as_ref();
    let (p, lut) = load_for_export(id)?;
    let bytes = match kind {
        ExportKind::File => to_file(&p, lut.as_deref())?,
        ExportKind::QrPng { px } => to_qr_png(&to_code(&p)?, px)?,
    };
    let exists = std::fs::symlink_metadata(path).is_ok();
    let why = if exists && !overwrite {
        "exists"
    } else if protected(lib, path)? {
        "protected"
    } else {
        return write_whole(path, &bytes, overwrite);
    };
    Err(PresetError::Io {
        cause: format!("{}: {why}", path.display()),
        why: Some(why.to_string()),
    })
}
