// SPDX-License-Identifier: GPL-3.0-or-later
//! One photo as an export with these settings would write it, for the picture and the size beside the choices
//! (S15 §5.2), and an estimate for all photos.
use super::{
    developed, encode_frame, encode_jpeg, exif_block, full_size, lib_fail, look_of, render_fail,
    resized, seed_of, validate_settings, ExportError, ExportFormat, ExportSettings, Fail, Resize,
};
use crate::edit::EditError;
use crate::library::{enforce_cap, io_err, kind_of, ItemKey, Library, StateDoc};
use crate::models;
use crate::render;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The pictures kept on disk: the ones a view may still be showing.
const DISK_CAP: u64 = 128 << 20;

/// The last photo rendered for a sample, 8 bit and resized: a new quality only encodes again. One picture, so up to
/// 3 bytes per pixel of the photo, until `clear`.
#[derive(Default)]
pub struct SampleCache(Mutex<Option<Held>>);

struct Held {
    hash: String,
    edit_hash: String,
    resize: Resize,
    img: image::RgbImage,
    /// The file size in the 16-bit formats asked for so far.
    sizes: Vec<(ExportFormat, u64)>,
}

impl SampleCache {
    /// Gives the memory back; the next sample renders again. Does not wait for a sample being made.
    pub fn clear(&self) {
        if let Ok(mut held) = self.0.try_lock() {
            *held = None;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportSample {
    /// Null when an export of this photo would fail; `problem` says why.
    pub picture: Option<SamplePicture>,
    /// The code the export's report would have for this photo.
    pub problem: Option<String>,
    /// Files the estimate is for.
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SamplePicture {
    /// A JPEG to show. With JPEG chosen it is byte for byte the file an export writes; else a picture of it.
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// The true size of this photo's file in the chosen format.
    pub bytes: u64,
    /// An estimate for all `files`: this photo's bytes per pixel times their pixels.
    pub estimated_bytes: u64,
}

/// Renders `key` as an export with `s` would and estimates the size of `all`. `s.dest`, `name`, `scope` and `jobs` do
/// not matter. The first call for a photo or a size takes as long as an export of it; a new quality only the time to
/// encode. Calls run one after the other, so a caller waits for its answer before it asks again.
pub fn sample(
    lib: &Library,
    cache: &SampleCache,
    key: &ItemKey,
    all: &[ItemKey],
    s: &ExportSettings,
) -> Result<ExportSample, ExportError> {
    validate_settings(s)?;
    let hash = match key {
        ItemKey::Hash(h) => h.clone(),
        ItemKey::Pending(p) => lib.ensure_hashed(p)?,
    };
    match picture(lib, cache, &hash, s) {
        Ok(mut p) => {
            let of_one = u64::from(p.width) * u64::from(p.height);
            let (files, px) = pixels(lib, all, s, &hash, of_one)?;
            p.estimated_bytes = (p.bytes as f64 * px as f64 / of_one.max(1) as f64).round() as u64;
            Ok(ExportSample {
                picture: Some(p),
                problem: None,
                files,
            })
        }
        Err(Fail::Lib(e)) => Err(e.into()),
        Err(Fail::Photo(code) | Fail::Stop(code) | Fail::Record(code)) => Ok(ExportSample {
            picture: None,
            problem: Some(code),
            files: all.len() as u64,
        }),
    }
}

/// How many files `all` makes and their pixels together; the photo `shown`, and one whose size is not known,
/// count as `of_one`.
fn pixels(
    lib: &Library,
    all: &[ItemKey],
    s: &ExportSettings,
    shown: &str,
    of_one: u64,
) -> Result<(u64, u64), EditError> {
    let (mut files, mut px) = (0, 0);
    let mut add = |hash: Option<&str>, doc: &StateDoc| {
        let size = match (hash, doc) {
            (Some(h), StateDoc::Current(d)) => full_size(lib, h, d),
            _ => None,
        };
        files += 1;
        px += size.map_or(of_one, |(w, h)| {
            let (w, h) = resized(w, h, s.resize);
            w as u64 * h as u64
        });
    };
    for key in all {
        let ItemKey::Hash(h) = key else {
            add(None, &StateDoc::Current(Default::default()));
            continue;
        };
        add(
            Some(h.as_str()).filter(|h| *h != shown),
            &lib.state(h)?.document,
        );
        if s.every_version {
            for (_, doc) in lib.other_versions(h)? {
                add(Some(h), &doc);
            }
        }
    }
    Ok((files, px))
}

fn picture(
    lib: &Library,
    cache: &SampleCache,
    hash: &str,
    s: &ExportSettings,
) -> Result<SamplePicture, Fail> {
    let photo = |code: &str| Fail::Photo(code.to_string());
    let st = lib.state(hash).map_err(lib_fail)?;
    let doc = match &st.document {
        StateDoc::Current(d) => d,
        StateDoc::Newer { .. } => return Err(photo("E_DOC_NEWER")),
        StateDoc::Unreadable { .. } => return Err(photo("E_DOC_PARSE")),
    };
    let edit_hash = crate::library::hash_doc(doc, &crate::presets::fingerprints_cached())
        .ok_or_else(|| photo("E_PRESET_MISSING"))?;
    if models::lacks_model(doc, crate::subject::available()) {
        return Err(photo(models::MISSING));
    }
    let source = st.original().ok_or_else(|| photo("E_EXPORT_OFFLINE"))?;
    if kind_of(source).is_none() {
        return Err(photo("E_FORMAT_UNSUPPORTED"));
    }
    let info = lib.info_get(hash).map_err(lib_fail)?;

    let mut held = cache.0.lock().unwrap_or_else(|p| p.into_inner());
    let jpeg = s.format == ExportFormat::Jpeg;
    let ready = held.take().filter(|h| {
        h.hash == hash
            && h.edit_hash == edit_hash
            && h.resize == s.resize
            && (jpeg || h.sizes.iter().any(|(f, _)| *f == s.format))
    });
    let now = match ready {
        Some(h) => h,
        None => {
            let look = look_of(doc)?;
            let _permit = crate::mem::acquire(crate::mem::Class::Interactive);
            let frame =
                render::guard(|| Ok(developed(source, &look, doc, s.resize, seed_of(hash))))
                    .map_err(|e| render_fail(&e))??;
            let img = render::quantize8(&frame);
            let mut sizes = Vec::new();
            if !jpeg {
                let file =
                    encode_frame(frame, s.format, s.quality, None).map_err(|e| render_fail(&e))?;
                sizes.push((s.format, file.len() as u64));
            }
            Held {
                hash: hash.to_string(),
                edit_hash,
                resize: s.resize,
                img,
                sizes,
            }
        }
    };
    let now = held.insert(now);
    let app1 = exif_block(source, s, &info);
    let quality = if jpeg { s.quality } else { 95 };
    let file = encode_jpeg(&now.img, quality, app1.as_deref()).map_err(|e| render_fail(&e))?;
    let size = now.sizes.iter().find(|(f, _)| *f == s.format);
    // the name changes with the bytes, so no view shows a picture it kept for another choice
    let name = format!("{}.jpg", blake3::hash(&file).to_hex());
    // under `thumbs`, the one folder of the cache no trip can have and the web view may read
    let out = lib.cache_dir().join("thumbs").join("sample").join(name);
    put(&out, &file).map_err(|e| lib_fail(io_err(e)))?;
    Ok(SamplePicture {
        path: out,
        width: now.img.width(),
        height: now.img.height(),
        bytes: size.map_or(file.len() as u64, |(_, n)| *n),
        estimated_bytes: 0,
    })
}

/// The caller holds the cache's lock, so there is one writer in this process; another one writes the same bytes.
fn put(out: &Path, file: &[u8]) -> std::io::Result<()> {
    let Some(dir) = out.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let tmp = out.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, file)?;
    std::fs::rename(&tmp, out)?;
    enforce_cap(dir, DISK_CAP, Some(out));
    Ok(())
}
