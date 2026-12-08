// SPDX-License-Identifier: GPL-3.0-or-later
//! S11-A17 and the sample set's own sanity. Set `RAWFLOW_SAMPLES` to the sample folder; unset,
//! every test that needs it prints its skip notice. The folder is only ever read.

mod common;

use std::path::{Path, PathBuf};

/// Every file under `dir` with its BLAKE3, sorted by path.
fn snapshot(dir: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            // Hidden files (`.DS_Store`, AppleDouble `._*`) are not samples; never read them.
            if p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let h = blake3::hash(&std::fs::read(&p).unwrap())
                .to_hex()
                .to_string();
            (p, h)
        })
        .collect()
}

fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The sample folder, or `None` after printing the skip notice.
fn samples_or_skip() -> Option<PathBuf> {
    match common::samples_dir().unwrap() {
        Some(d) => Some(d),
        None => {
            common::skip("samples", "RAWFLOW_SAMPLES unset or not a folder");
            None
        }
    }
}

#[test]
fn s11_a17_card_path_is_an_error() {
    assert!(common::samples_dir_from(Some("/Volumes/Sony A6100")).is_err());
    assert!(common::samples_dir_from(Some("/Volumes/Sony A6100/DCIM/100MSDCF")).is_err());
    assert_eq!(common::samples_dir_from(None), Ok(None));
    assert_eq!(
        common::samples_dir_from(Some("/nonexistent/rawflow-samples")),
        Ok(None)
    );
}

#[test]
fn s11_a17_samples_listing() {
    let Some(dir) = samples_or_skip() else { return };
    let snap = snapshot(&dir);
    assert!(!snap.is_empty(), "{} holds no file", dir.display());
    assert!(
        snap.iter().any(|(p, _)| ext(p) == "arw"),
        "{} holds no ARW",
        dir.display()
    );
}

#[test]
fn s11_a17_samples_untouched_by_reading() {
    let Some(dir) = samples_or_skip() else { return };
    let before = snapshot(&dir);
    for (p, _) in &before {
        match ext(p).as_str() {
            "arw" => {
                use rawler::decoders::RawDecodeParams;
                use rawler::rawsource::RawSource;
                let src = RawSource::new(p).unwrap();
                let dec = rawler::get_decoder(&src).unwrap();
                let params = RawDecodeParams::default();
                dec.raw_metadata(&src, &params)
                    .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                dec.raw_image(&src, &params, false)
                    .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            }
            "jpg" | "jpeg" => {
                image::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            }
            _ => {} // hashed and listed, not decoded
        }
    }
    assert_eq!(before, snapshot(&dir), "the sample set changed");
}
