// SPDX-License-Identifier: GPL-3.0-or-later
//! EXIF of the original, read (S04 item 30) and written into exported JPEGs (S08 §2 item 4).
//! `read` takes the fields from the RAW through rawler and from JPEG, PNG and TIFF through `tiff::Tiff`;
//! `app1` writes a fresh APP1 block with only the fields S08 lists (no IFD1, no maker note, no serials).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::EditError;
use crate::export::MetadataMode;
use crate::library::{kind_of, FileKind, Gps, Meta, PhotoInfo, Ratio};
use crate::tiff::Tiff;
use std::path::Path;

fn unreadable(path: &Path, cause: impl std::fmt::Display) -> EditError {
    EditError::FileUnreadable {
        path: path.to_string_lossy().into_owned(),
        cause: cause.to_string(),
    }
}

/// The metadata of the original at `path`. A path that is missing or cannot be read is
/// `E_FILE_UNREADABLE`; an extension outside S04 item 1 is `E_FORMAT_UNSUPPORTED`.
pub fn read(path: &Path) -> Result<Meta, EditError> {
    let Some(kind) = kind_of(path) else {
        return Err(EditError::FormatUnsupported {
            path: path.to_string_lossy().into_owned(),
        });
    };
    std::fs::metadata(path).map_err(|e| unreadable(path, e))?;
    // A decoder that panics on a damaged file is a file that cannot be read.
    std::panic::catch_unwind(|| match kind {
        FileKind::Raw => read_raw(path),
        _ => read_image(path, kind),
    })
    .unwrap_or_else(|_| Err(unreadable(path, "the decoder failed")))
}

fn ratio_of(r: Ratio) -> Option<f64> {
    (r.1 != 0 && r.0 != 0).then(|| f64::from(r.0) / f64::from(r.1))
}

/// `"2026:03:05 10:00:00"` → `"2026-03-05T10:00:00"`.
fn iso_of_exif(s: &str) -> String {
    s.trim().replacen(':', "-", 2).replacen(' ', "T", 1)
}

/// `"2026-03-05T10:00:00"` → `"2026:03:05 10:00:00"`.
fn exif_of_iso(s: &str) -> String {
    match s.split_once('T') {
        Some((d, t)) => format!("{} {t}", d.replace('-', ":")),
        None => s.replace('-', ":"),
    }
}

/// Enough for the metadata at the start of a RAW, and for any JPEG metadata segment (64 KiB at most).
const HEAD: u64 = 128 * 1024;

/// `Meta::captured_at` alone, from the start of the file. rawler loads a whole RAW to read one tag, which takes
/// minutes for a card. A file whose date is not found there is read in full.
// shortcut: RAF and CR3 are not TIFF, so they are still read in full; parse their headers when a slow card shows up.
pub fn captured_at(path: &Path) -> Option<String> {
    captured_in_head(path).or_else(|| read(path).ok()?.captured_at)
}

fn captured_in_head(path: &Path) -> Option<String> {
    use std::io::Read;
    let kind = kind_of(path)?;
    let mut head = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut head)
        .ok()?;
    let mut meta = Meta::default();
    match kind {
        FileKind::Raw => parse_tiff(&head, &mut meta),
        FileKind::Jpeg => parse_tiff(jpeg_exif(&head)?, &mut meta),
        _ => return None,
    }
    meta.captured_at
}

fn read_raw(path: &Path) -> Result<Meta, EditError> {
    use rawler::decoders::RawDecodeParams;
    let src = rawler::rawsource::RawSource::new(path).map_err(|e| unreadable(path, e))?;
    let dec = rawler::get_decoder(&src).map_err(|e| unreadable(path, e))?;
    let params = RawDecodeParams::default();
    let md = dec
        .raw_metadata(&src, &params)
        .map_err(|e| unreadable(path, e))?;
    let (width, height) = dec
        .raw_image(&src, &params, true)
        .map_or((0, 0), |i| (i.width as u32, i.height as u32));
    let e = &md.exif;
    let rat = |r: &rawler::formats::tiff::Rational| -> Ratio { (r.n, r.d) };
    let rats = |a: &[rawler::formats::tiff::Rational; 3]| -> [Ratio; 3] { a.each_ref().map(rat) };
    let text = |s: &String| {
        let t = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        (!t.is_empty()).then(|| t.to_string())
    };
    let exposure_time = e.exposure_time.as_ref().map(rat);
    let fnumber = e.fnumber.as_ref().map(rat);
    let focal_length = e.focal_length.as_ref().map(rat);
    let gps = e.gps.as_ref().map(|g| Gps {
        version: g.gps_version_id,
        lat_ref: g.gps_latitude_ref.as_ref().and_then(text),
        lat: g.gps_latitude.as_ref().map(rats),
        lon_ref: g.gps_longitude_ref.as_ref().and_then(text),
        lon: g.gps_longitude.as_ref().map(rats),
        alt_ref: g.gps_altitude_ref,
        alt: g.gps_altitude.as_ref().map(rat),
        timestamp: g.gps_timestamp.as_ref().map(rats),
        date_stamp: None,
    });
    let lens = e
        .lens_model
        .clone()
        .or_else(|| md.lens.as_ref().map(|l| l.lens_model.clone()));
    Ok(Meta {
        captured_at: e.date_time_original.as_deref().map(iso_of_exif),
        width,
        height,
        orientation: e.orientation.filter(|o| (1..=8).contains(o)).unwrap_or(1),
        camera: (!md.model.is_empty()).then(|| md.model.clone()),
        lens: lens.as_ref().and_then(text),
        iso: e.iso_speed_ratings.map(u32::from).or(e.iso_speed),
        shutter_s: exposure_time.and_then(ratio_of),
        aperture: fnumber.and_then(ratio_of),
        focal_mm: focal_length.and_then(ratio_of),
        make: text(&md.make),
        model: text(&md.model),
        offset_time_original: e.offset_time_original.as_ref().and_then(text),
        artist: e.artist.as_ref().and_then(text),
        copyright: e.copyright.as_ref().and_then(text),
        exposure_time,
        fnumber,
        focal_length,
        gps: gps.filter(|g| *g != Gps::default()),
    })
}

fn read_image(path: &Path, kind: FileKind) -> Result<Meta, EditError> {
    use image::ImageDecoder;
    let bytes = std::fs::read(path).map_err(|e| unreadable(path, e))?;
    let mut meta = Meta::default();
    let tiff: Option<&[u8]> = match kind {
        FileKind::Jpeg => jpeg_exif(&bytes),
        FileKind::Png => png_exif(&bytes),
        _ => Some(bytes.as_slice()),
    };
    if let Some(t) = tiff {
        parse_tiff(t, &mut meta);
    }
    let mut dec = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| unreadable(path, e))?
        .into_decoder()
        .map_err(|e| unreadable(path, e))?;
    (meta.width, meta.height) = dec.dimensions();
    meta.orientation = dec.orientation().map_or(1, |o| o.to_exif().into());
    Ok(meta)
}

/// The TIFF block of the APP1 "Exif\0\0" segment of a JPEG.
fn jpeg_exif(j: &[u8]) -> Option<&[u8]> {
    let mut i = 2usize;
    while j.get(i) == Some(&0xFF) {
        let marker = *j.get(i + 1)?;
        if marker == 0xDA || marker == 0xD9 {
            return None; // start of scan: no more metadata segments
        }
        if marker == 0xFF {
            i += 1; // fill byte
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*j.get(i + 2)?, *j.get(i + 3)?]));
        let end = i.checked_add(2)?.checked_add(len)?;
        let seg = j.get(i + 4..end)?;
        if marker == 0xE1 {
            if let Some(t) = seg.strip_prefix(b"Exif\0\0") {
                return Some(t);
            }
        }
        i = end;
    }
    None
}

/// The data of the `eXIf` chunk of a PNG (a TIFF block).
fn png_exif(p: &[u8]) -> Option<&[u8]> {
    let mut i = 8usize;
    loop {
        let len = u32::from_be_bytes(p.get(i..i + 4)?.try_into().ok()?) as usize;
        let kind = p.get(i + 4..i + 8)?;
        let data = p.get(i + 8..i.checked_add(8)?.checked_add(len)?)?;
        if kind == b"eXIf" {
            return Some(data.strip_prefix(b"Exif\0\0").unwrap_or(data));
        }
        if kind == b"IEND" {
            return None;
        }
        i = i.checked_add(12)?.checked_add(len)?;
    }
}

/// Reads typed values of a TIFF block.
struct Rd<'a> {
    t: Tiff<'a>,
    b: &'a [u8],
}

impl Rd<'_> {
    /// `(type, count, offset of the value)` of `tag` in the IFD at `ifd`.
    fn loc(&self, ifd: usize, tag: u16) -> Option<(u16, usize, usize)> {
        let (ty, count, field) = self.t.entry(ifd, tag)?;
        let unit: usize = match ty {
            1 | 2 | 7 => 1,
            3 => 2,
            4 => 4,
            5 => 8,
            _ => return None,
        };
        let count = count as usize;
        let off = if unit.checked_mul(count)? <= 4 {
            field
        } else {
            self.t.u32(field)? as usize
        };
        Some((ty, count, off))
    }

    fn ascii(&self, ifd: usize, tag: u16) -> Option<String> {
        let (ty, count, off) = self.loc(ifd, tag)?;
        if ty != 2 {
            return None;
        }
        let raw = self.b.get(off..off.checked_add(count)?)?;
        let s = String::from_utf8_lossy(raw);
        let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        (!s.is_empty()).then(|| s.to_string())
    }

    fn number(&self, ifd: usize, tag: u16) -> Option<u32> {
        let (ty, _, off) = self.loc(ifd, tag)?;
        match ty {
            3 => self.t.u16(off).map(u32::from),
            4 => self.t.u32(off),
            _ => None,
        }
    }

    fn pointer(&self, ifd: usize, tag: u16) -> Option<usize> {
        let (ty, _, off) = self.loc(ifd, tag)?;
        (ty == 4).then(|| self.t.u32(off).map(|v| v as usize))?
    }

    fn bytes(&self, ifd: usize, tag: u16, n: usize) -> Option<Vec<u8>> {
        let (ty, count, off) = self.loc(ifd, tag)?;
        if (ty != 1 && ty != 7) || count < n {
            return None;
        }
        Some(self.b.get(off..off.checked_add(n)?)?.to_vec())
    }

    fn ratios<const N: usize>(&self, ifd: usize, tag: u16) -> Option<[Ratio; N]> {
        let (ty, count, off) = self.loc(ifd, tag)?;
        if ty != 5 || count < N {
            return None;
        }
        let mut out = [(0, 0); N];
        for (i, o) in out.iter_mut().enumerate() {
            let at = off.checked_add(i * 8)?;
            *o = (self.t.u32(at)?, self.t.u32(at.checked_add(4)?)?);
        }
        Some(out)
    }
}

/// Fills `meta` from IFD0, the Exif IFD and the GPS IFD of a TIFF block.
fn parse_tiff(b: &[u8], meta: &mut Meta) {
    let Some(t) = Tiff::new(b) else { return };
    let Some(ifd0) = t.ifd0() else { return };
    let rd = Rd { t, b };
    meta.make = rd.ascii(ifd0, 0x010F);
    meta.model = rd.ascii(ifd0, 0x0110);
    meta.artist = rd.ascii(ifd0, 0x013B);
    meta.copyright = rd.ascii(ifd0, 0x8298);
    meta.camera = meta.model.clone();
    if let Some(o) = rd.number(ifd0, 0x0112).filter(|o| (1..=8).contains(o)) {
        meta.orientation = o as u16;
    }
    if let Some(ex) = rd.pointer(ifd0, 0x8769) {
        meta.exposure_time = rd.ratios::<1>(ex, 0x829A).map(|[r]| r);
        meta.fnumber = rd.ratios::<1>(ex, 0x829D).map(|[r]| r);
        meta.focal_length = rd.ratios::<1>(ex, 0x920A).map(|[r]| r);
        meta.shutter_s = meta.exposure_time.and_then(ratio_of);
        meta.aperture = meta.fnumber.and_then(ratio_of);
        meta.focal_mm = meta.focal_length.and_then(ratio_of);
        meta.iso = rd.number(ex, 0x8827).filter(|i| *i > 0);
        meta.captured_at = rd.ascii(ex, 0x9003).map(|s| iso_of_exif(&s));
        meta.offset_time_original = rd.ascii(ex, 0x9011);
        meta.lens = rd.ascii(ex, 0xA434);
    }
    if let Some(g) = rd.pointer(ifd0, 0x8825) {
        let gps = Gps {
            version: rd
                .bytes(g, 0x00, 4)
                .and_then(|v| <[u8; 4]>::try_from(v).ok()),
            lat_ref: rd.ascii(g, 0x01),
            lat: rd.ratios::<3>(g, 0x02),
            lon_ref: rd.ascii(g, 0x03),
            lon: rd.ratios::<3>(g, 0x04),
            alt_ref: rd.bytes(g, 0x05, 1).and_then(|v| v.first().copied()),
            alt: rd.ratios::<1>(g, 0x06).map(|[r]| r),
            timestamp: rd.ratios::<3>(g, 0x07),
            date_stamp: rd.ascii(g, 0x1D),
        };
        if gps != Gps::default() {
            meta.gps = Some(gps);
        }
    }
}

// ---------- writing ----------

enum Val {
    Byte(Vec<u8>),
    Ascii(String),
    Short(u16),
    Long(u32),
    Rational(Vec<Ratio>),
}

struct Entry {
    tag: u16,
    val: Val,
}

impl Val {
    /// `(TIFF type, count, little-endian bytes)`.
    fn encode(&self) -> (u16, u32, Vec<u8>) {
        match self {
            Val::Byte(b) => (1, b.len() as u32, b.clone()),
            Val::Ascii(s) => {
                let mut b: Vec<u8> = s.bytes().filter(|c| *c != 0).take(1000).collect();
                b.push(0);
                (2, b.len() as u32, b)
            }
            Val::Short(v) => (3, 1, v.to_le_bytes().to_vec()),
            Val::Long(v) => (4, 1, v.to_le_bytes().to_vec()),
            Val::Rational(r) => (
                5,
                r.len() as u32,
                r.iter()
                    .flat_map(|(n, d)| n.to_le_bytes().into_iter().chain(d.to_le_bytes()))
                    .collect(),
            ),
        }
    }
}

fn ifd_size(n: usize) -> usize {
    2 + 12 * n + 4
}

fn write_ifd(out: &mut Vec<u8>, data: &mut Vec<u8>, data_start: usize, entries: &[Entry]) {
    out.extend((entries.len() as u16).to_le_bytes());
    for e in entries {
        let (ty, count, bytes) = e.val.encode();
        out.extend(e.tag.to_le_bytes());
        out.extend(ty.to_le_bytes());
        out.extend(count.to_le_bytes());
        if bytes.len() <= 4 {
            out.extend(&bytes);
            out.extend(std::iter::repeat_n(0u8, 4 - bytes.len()));
        } else {
            out.extend(((data_start + data.len()) as u32).to_le_bytes());
            data.extend(&bytes);
            if data.len() % 2 == 1 {
                data.push(0);
            }
        }
    }
    out.extend(0u32.to_le_bytes()); // no next IFD: no thumbnail
}

/// A little-endian TIFF block: IFD0, then the Exif IFD and the GPS IFD when they have entries.
fn build_tiff(mut ifd0: Vec<Entry>, mut exif: Vec<Entry>, mut gps: Vec<Entry>) -> Vec<u8> {
    if !exif.is_empty() {
        ifd0.push(Entry {
            tag: 0x8769,
            val: Val::Long(0),
        });
    }
    if !gps.is_empty() {
        ifd0.push(Entry {
            tag: 0x8825,
            val: Val::Long(0),
        });
    }
    for ifd in [&mut ifd0, &mut exif, &mut gps] {
        ifd.sort_by_key(|e| e.tag);
    }
    let size = |ifd: &[Entry]| {
        if ifd.is_empty() {
            0
        } else {
            ifd_size(ifd.len())
        }
    };
    let off_exif = 8 + size(&ifd0);
    let off_gps = off_exif + size(&exif);
    let data_start = off_gps + size(&gps);
    for e in &mut ifd0 {
        match e.tag {
            0x8769 => e.val = Val::Long(off_exif as u32),
            0x8825 => e.val = Val::Long(off_gps as u32),
            _ => {}
        }
    }
    let mut out = b"II*\0".to_vec();
    out.extend(8u32.to_le_bytes());
    let mut data = Vec::new();
    for ifd in [&ifd0, &exif, &gps] {
        if !ifd.is_empty() {
            write_ifd(&mut out, &mut data, data_start, ifd);
        }
    }
    out.extend(data);
    out
}

fn text(tag: u16, v: &Option<String>) -> Option<Entry> {
    v.as_ref().filter(|s| !s.is_empty()).map(|s| Entry {
        tag,
        val: Val::Ascii(s.clone()),
    })
}

fn rational(tag: u16, v: Option<Ratio>) -> Option<Entry> {
    v.map(|r| Entry {
        tag,
        val: Val::Rational(vec![r]),
    })
}

fn gps_entries(g: &Gps) -> Vec<Entry> {
    let mut v = Vec::new();
    let mut put = |e: Option<Entry>| v.extend(e);
    put(g.version.map(|b| Entry {
        tag: 0x00,
        val: Val::Byte(b.to_vec()),
    }));
    put(text(0x01, &g.lat_ref));
    put(g.lat.map(|r| Entry {
        tag: 0x02,
        val: Val::Rational(r.to_vec()),
    }));
    put(text(0x03, &g.lon_ref));
    put(g.lon.map(|r| Entry {
        tag: 0x04,
        val: Val::Rational(r.to_vec()),
    }));
    put(g.alt_ref.map(|b| Entry {
        tag: 0x05,
        val: Val::Byte(vec![b]),
    }));
    put(rational(0x06, g.alt));
    put(g.timestamp.map(|r| Entry {
        tag: 0x07,
        val: Val::Rational(r.to_vec()),
    }));
    put(text(0x1D, &g.date_stamp));
    v
}

/// The whole APP1 "Exif\0\0" segment (marker, length, payload) for an exported JPEG (S08 §2 item 4).
/// `All` writes Make, Model, LensModel, ExposureTime, FNumber, ISOSpeedRatings, FocalLength,
/// DateTimeOriginal, OffsetTimeOriginal, the GPS IFD, Artist, Copyright; `NoGps` the same without the
/// GPS IFD; every mode writes Orientation = 1 and ColorSpace = sRGB. A field the original lacks is left
/// out. There is no IFD1.
pub fn app1(meta: &Meta, mode: MetadataMode) -> Vec<u8> {
    app1_with(meta, &PhotoInfo::default(), mode)
}

/// Windows' `XP…` tags: UTF-16LE bytes with a closing NUL.
fn xp(tag: u16, s: &str) -> Option<Entry> {
    (!s.is_empty()).then(|| Entry {
        tag,
        val: Val::Byte(
            s.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect(),
        ),
    })
}

/// `app1` plus what the person wrote about the photo (S04 item 33): title as ImageDescription, caption as
/// XPComment, keywords as XPKeywords (joined by `;`); creator and copyright replace the original's Artist and
/// Copyright. Mode `None` writes none of them.
pub fn app1_with(meta: &Meta, info: &PhotoInfo, mode: MetadataMode) -> Vec<u8> {
    let mut ifd0 = vec![Entry {
        tag: 0x0112,
        val: Val::Short(1),
    }];
    let mut exif = vec![Entry {
        tag: 0xA001,
        val: Val::Short(1),
    }];
    let mut gps = Vec::new();
    if mode != MetadataMode::None {
        ifd0.extend(text(0x010F, &meta.make));
        ifd0.extend(text(0x0110, &meta.model));
        let own = |s: &String| (!s.is_empty()).then(|| s.clone());
        ifd0.extend(text(0x010E, &own(&info.title)));
        ifd0.extend(text(
            0x013B,
            &own(&info.creator).or_else(|| meta.artist.clone()),
        ));
        ifd0.extend(text(
            0x8298,
            &own(&info.copyright).or_else(|| meta.copyright.clone()),
        ));
        ifd0.extend(xp(0x9C9C, &info.caption));
        ifd0.extend(xp(0x9C9E, &info.keywords.join(";")));
        exif.extend(rational(0x829A, meta.exposure_time));
        exif.extend(rational(0x829D, meta.fnumber));
        exif.extend(meta.iso.filter(|i| *i > 0).map(|i| Entry {
            tag: 0x8827,
            val: Val::Short(i.min(65535) as u16),
        }));
        exif.extend(meta.captured_at.as_deref().map(|c| Entry {
            tag: 0x9003,
            val: Val::Ascii(exif_of_iso(c)),
        }));
        exif.extend(text(0x9011, &meta.offset_time_original));
        exif.extend(rational(0x920A, meta.focal_length));
        exif.extend(text(0xA434, &meta.lens));
        if mode == MetadataMode::All {
            if let Some(g) = &meta.gps {
                gps = gps_entries(g);
            }
        }
    }
    let tiff = build_tiff(ifd0, exif, gps);
    // an APP1 segment holds at most 65533 bytes: too much metadata falls back to the minimal block
    let Ok(len) = u16::try_from(tiff.len() + 8) else {
        return app1(&Meta::default(), MetadataMode::None);
    };
    let mut seg = vec![0xFF, 0xE1];
    seg.extend(len.to_be_bytes());
    seg.extend(b"Exif\0\0");
    seg.extend(tiff);
    seg
}

/// `jpeg` with a fresh APP1 block (all fields, GPS included) read from the original `src`, for
/// `render::render` (the v1 CLI paths). The paired-JPG copy of v1 is gone (S08 §2 item 4); `None` when `src`
/// cannot be read.
#[doc(hidden)]
pub fn with_exif(jpeg: &[u8], src: &Path, _w: u32, _h: u32) -> Option<Vec<u8>> {
    let m = read(src).ok()?;
    // a source without any EXIF field gets no block at all (as before)
    let any = [
        &m.make,
        &m.model,
        &m.lens,
        &m.captured_at,
        &m.artist,
        &m.copyright,
    ]
    .iter()
    .any(|f| f.is_some())
        || m.iso.is_some()
        || m.exposure_time.is_some()
        || m.fnumber.is_some()
        || m.focal_length.is_some()
        || m.gps.is_some();
    any.then(|| insert_app1(jpeg, &app1(&m, MetadataMode::All)))?
}

/// `jpeg` with the APP1 segment inserted right after SOI; `None` when `jpeg` does not start with SOI.
pub fn insert_app1(jpeg: &[u8], app1: &[u8]) -> Option<Vec<u8>> {
    let (soi, rest) = (jpeg.get(..2)?, jpeg.get(2..)?);
    if soi != [0xFF, 0xD8] {
        return None;
    }
    let mut out = Vec::with_capacity(jpeg.len() + app1.len());
    out.extend_from_slice(soi);
    out.extend_from_slice(app1);
    out.extend_from_slice(rest);
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn sample() -> Meta {
        Meta {
            captured_at: Some("2026-03-05T10:00:01".to_string()),
            make: Some("SONY".to_string()),
            model: Some("ILCE-7M4".to_string()),
            lens: Some("FE 35mm F1.8".to_string()),
            iso: Some(400),
            exposure_time: Some((1, 250)),
            fnumber: Some((28, 10)),
            focal_length: Some((35, 1)),
            offset_time_original: Some("+01:00".to_string()),
            artist: Some("Me".to_string()),
            gps: Some(Gps {
                version: Some([2, 3, 0, 0]),
                lat_ref: Some("N".to_string()),
                lat: Some([(52, 1), (30, 1), (15, 1)]),
                lon_ref: Some("E".to_string()),
                lon: Some([(13, 1), (24, 1), (0, 1)]),
                ..Gps::default()
            }),
            ..Meta::default()
        }
    }

    /// The date comes from the start of the file: neither file here is one `read` can open.
    #[test]
    fn s13_a20_the_date_is_read_from_the_start_of_the_file() {
        let dir = std::env::temp_dir().join(format!("rawflow-exif-head-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let seg = app1(&sample(), MetadataMode::All);
        let raw = dir.join("a.arw");
        std::fs::write(&raw, seg.get(10..).unwrap()).unwrap();
        let jpg = dir.join("a.jpg");
        std::fs::write(&jpg, [&[0xFF, 0xD8], seg.as_slice()].concat()).unwrap();
        let none = dir.join("b.arw");
        std::fs::write(&none, b"II*\0 not a photo").unwrap();
        for p in [&raw, &jpg] {
            assert!(read(p).is_err());
            assert_eq!(captured_at(p), sample().captured_at);
        }
        assert_eq!(captured_at(&none), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn parsed(seg: &[u8]) -> Meta {
        let mut m = Meta::default();
        parse_tiff(seg.get(10..).unwrap(), &mut m);
        m
    }

    #[test]
    fn writes_what_it_reads() {
        let m = sample();
        let all = parsed(&app1(&m, MetadataMode::All));
        assert_eq!(all.model, m.model);
        assert_eq!(all.captured_at, m.captured_at);
        assert_eq!(all.exposure_time, m.exposure_time);
        assert_eq!(all.iso, Some(400));
        assert_eq!(all.gps, m.gps);
        assert_eq!(all.artist, m.artist);
        assert_eq!(all.copyright, None, "a field the original lacks is absent");
        let no_gps = parsed(&app1(&m, MetadataMode::NoGps));
        assert_eq!((no_gps.gps, no_gps.model), (None, m.model.clone()));
        let none = parsed(&app1(&m, MetadataMode::None));
        assert_eq!((none.model, none.captured_at, none.gps), (None, None, None));
        assert_eq!(none.orientation, 1);
    }

    #[test]
    fn segment_has_a_length_and_no_thumbnail() {
        let seg = app1(&sample(), MetadataMode::All);
        assert_eq!(&seg[..2], [0xFF, 0xE1]);
        assert_eq!(
            usize::from(u16::from_be_bytes([seg[2], seg[3]])) + 2,
            seg.len()
        );
        let t = Tiff::new(&seg[10..]).unwrap();
        let n = t.u16(t.ifd0().unwrap()).unwrap() as usize;
        assert_eq!(t.u32(t.ifd0().unwrap() + 2 + 12 * n), Some(0), "no IFD1");
    }

    #[test]
    fn insert_goes_after_soi() {
        let j = [0xFF, 0xD8, 0xFF, 0xD9];
        let out = insert_app1(&j, &app1(&sample(), MetadataMode::None)).unwrap();
        assert_eq!(&out[..4], [0xFF, 0xD8, 0xFF, 0xE1]);
        assert!(jpeg_exif(&out).is_some());
        assert!(insert_app1(&[1, 2, 3], &[]).is_none());
    }
}
