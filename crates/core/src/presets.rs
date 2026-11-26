// SPDX-License-Identifier: GPL-3.0-or-later
//! Preset library on disk + the validator used by `rawflow presets validate` and CI (SPEC §3d).

use crate::look::{validate_basic, Preset};
use crate::lut::Lut;
use crate::render::Look;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MAX_PRESET_BYTES: u64 = 64 * 1024;
pub const LICENCES: [&str; 4] = ["CC0-1.0", "CC-BY-4.0", "CC-BY-SA-4.0", "MIT"];
pub const DEFAULT_PRESET: &str = "true-natural";
/// Data files that live next to presets but are not presets (look auto).
pub const NON_PRESET_FILES: [&str; 3] = ["rules.json", "scenes.json", "scene-embeddings.json"];

/// Bundled presets folder. Override with RAWFLOW_PRESETS_DIR.
/// ponytail: points at the source tree until P6 packaging installs presets next to the binary.
pub fn presets_dir() -> PathBuf {
    std::env::var_os("RAWFLOW_PRESETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"))
}

/// All `*.json` preset files under `dir` (recursive; `cc-by-sa/` included).
pub fn preset_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "json")
                && !p
                    .file_name()
                    .is_some_and(|n| NON_PRESET_FILES.iter().any(|f| n == *f))
            {
                out.push(p);
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, &mut v);
    v.sort();
    v
}

fn trademark_words(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("trademark-words.txt"))
        .or_else(|_| std::fs::read_to_string(presets_dir().join("trademark-words.txt")))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// Load one preset (+ LUT) and run every check. Ok(look) or the list of problems.
pub fn load_checked(path: &Path, trademarks: &[String]) -> Result<Look, Vec<String>> {
    let mut errs = Vec::new();
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if len > MAX_PRESET_BYTES {
        errs.push(format!("file is {len} bytes, limit {MAX_PRESET_BYTES}"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| vec![e.to_string()])?;
    let preset: Preset = serde_json::from_str(&text).map_err(|e| vec![format!("schema: {e}")])?;
    if preset.schema != 1 {
        errs.push(format!(
            "schema {} not supported (expected 1)",
            preset.schema
        ));
    }
    let id_ok = !preset.id.is_empty()
        && preset
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !id_ok {
        errs.push(format!(
            "id {:?} must be lowercase letters, digits and '-'",
            preset.id
        ));
    }
    if preset.name.trim().is_empty() {
        errs.push("name is empty".into());
    }
    if let Err(e) = validate_basic(&preset.adjust) {
        errs.push(format!("adjust: {e}"));
    }
    if !(-2.0..=2.0).contains(&preset.normalize.exposure_target_ev) {
        errs.push("normalize.exposure_target_ev out of range -2..2".into());
    }
    let a = &preset.attribution;
    if !a.verified {
        errs.push("attribution.verified must be true".into());
    }
    match a.license.as_deref() {
        None | Some("") => errs.push("attribution.license is missing".into()),
        Some(l) if !LICENCES.contains(&l) => errs.push(format!(
            "licence {l} not allowed (allowed: {})",
            LICENCES.join(", ")
        )),
        Some("CC-BY-SA-4.0") if !path.components().any(|c| c.as_os_str() == "cc-by-sa") => {
            errs.push("CC-BY-SA presets must live under presets/cc-by-sa/".into())
        }
        Some(l) if l.starts_with("CC-BY") && a.authors.iter().all(|x| x.name.trim().is_empty()) => {
            errs.push("CC-BY needs an author name".into())
        }
        _ => {}
    }
    if a.authors.is_empty() {
        errs.push("attribution.authors is empty".into());
    }
    // Whole-word match, so "acros" blocks "Acros 100" but not "Across".
    let words = |s: &str| {
        format!(
            " {} ",
            s.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    let hay = words(&format!("{} {}", preset.id, preset.name));
    for w in trademarks {
        if hay.contains(&words(w)) {
            errs.push(format!("name/id contains trademark word {w:?}"));
        }
    }
    let mut lut = None;
    if let Some(l) = &preset.lut {
        if l.input_space != "srgb_display" {
            errs.push(format!(
                "lut.input_space {:?} not supported (srgb_display only)",
                l.input_space
            ));
        }
        if !(0.0..=1.5).contains(&l.strength) {
            errs.push("lut.strength out of range 0..1.5".into());
        }
        let lp = path.parent().unwrap_or(Path::new(".")).join(&l.file);
        if l.file.contains("..") || Path::new(&l.file).is_absolute() {
            errs.push("lut.file must be a relative path inside the preset folder".into());
        } else {
            match Lut::load(&lp) {
                Ok(x) => lut = Some(x),
                Err(e) => errs.push(format!("lut: {e}")),
            }
        }
    }
    if errs.is_empty() {
        Ok(Look { preset, lut })
    } else {
        Err(errs)
    }
}

/// Validate files/folders. Returns file → problems (empty = valid); duplicate ids are problems too.
pub fn validate(paths: &[PathBuf]) -> BTreeMap<String, Vec<String>> {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            files.extend(preset_files(p));
        } else {
            files.push(p.clone());
        }
    }
    let mut out = BTreeMap::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for f in files {
        let tm = trademark_words(f.parent().unwrap_or(Path::new(".")));
        let key = f.display().to_string();
        let errs = match load_checked(&f, &tm) {
            Ok(look) => match seen.insert(look.preset.id.clone(), key.clone()) {
                Some(other) => vec![format!(
                    "duplicate id {:?} (also in {other})",
                    look.preset.id
                )],
                None => vec![],
            },
            Err(e) => e,
        };
        out.insert(key, errs);
    }
    out
}

/// Preset id → blake3 of the preset file and its LUT bytes. Cheap (no parsing beyond the id
/// and lut path), so it runs on every shoot open.
pub fn fingerprints() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for f in preset_files(&presets_dir()) {
        let Ok(bytes) = std::fs::read(&f) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let Some(id) = v.get("id").and_then(|x| x.as_str()) else {
            continue;
        };
        let mut h = blake3::Hasher::new();
        h.update(&bytes);
        if let Some(lut) = v.pointer("/lut/file").and_then(|x| x.as_str()) {
            if let Ok(b) = std::fs::read(f.parent().unwrap_or(Path::new(".")).join(lut)) {
                h.update(&b);
            }
        }
        out.insert(id.to_string(), h.finalize().to_hex()[..16].to_string());
    }
    out
}

/// Every valid bundled preset, by id.
pub fn load_all() -> BTreeMap<String, Look> {
    let dir = presets_dir();
    let tm = trademark_words(&dir);
    preset_files(&dir)
        .iter()
        .filter_map(|f| load_checked(f, &tm).ok())
        .map(|l| (l.preset.id.clone(), l))
        .collect()
}

pub fn find(id: &str) -> Result<Look, String> {
    // Accept `id` or the stored `id@version` key.
    let id = id.split('@').next().unwrap_or(id);
    load_all()
        .remove(id)
        .ok_or_else(|| format!("no valid preset {id:?} in {}", presets_dir().display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bad-presets")
    }

    /// Exit criterion: every bad fixture is rejected for its reason; bundled presets all pass.
    #[test]
    fn rejects_each_bad_fixture_and_accepts_bundled() {
        let r = validate(&[fixtures()]);
        let expect = [
            ("unverified.json", "verified must be true"),
            ("no-licence.json", "license is missing"),
            ("bad-licence.json", "not allowed"),
            ("sa-outside.json", "cc-by-sa"),
            ("trademark.json", "trademark"),
            ("unknown-field.json", "unknown field"),
            ("out-of-range.json", "out of range"),
            ("missing-lut.json", "lut:"),
            ("bad-id.json", "lowercase"),
            ("dup-b.json", "duplicate id"),
        ];
        for (file, why) in expect {
            let (_, errs) = r
                .iter()
                .find(|(k, _)| k.ends_with(file))
                .unwrap_or_else(|| panic!("fixture {file} missing"));
            assert!(
                errs.iter().any(|e| e.contains(why)),
                "{file}: expected {why:?}, got {errs:?}"
            );
        }
        let bundled = validate(&[presets_dir()]);
        assert!(bundled.len() >= 2);
        for (f, errs) in bundled {
            assert!(errs.is_empty(), "{f}: {errs:?}");
        }
    }
}
