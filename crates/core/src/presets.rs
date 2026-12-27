// SPDX-License-Identifier: GPL-3.0-or-later
//! Preset library on disk + the validator used by `rawflow presets validate` and CI (SPEC §3d).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::lut::Lut;
use crate::preset;
use crate::render::Look;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MAX_PRESET_BYTES: u64 = 64 * 1024;
pub const LICENCES: [&str; 4] = ["CC0-1.0", "CC-BY-4.0", "CC-BY-SA-4.0", "MIT"];
pub const DEFAULT_PRESET: &str = "true-natural";
/// Data files that live next to presets but are not presets (look auto).
pub const NON_PRESET_FILES: [&str; 3] = ["rules.json", "scenes.json", "scene-embeddings.json"];

/// Serialises the unit tests (any module) that set or read RAWFLOW_PRESETS_DIR.
#[cfg(test)]
pub(crate) static PRESETS_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Bundled presets folder: RAWFLOW_PRESETS_DIR, else `presets/` beside the binary (release archive) or in
/// `Contents/Resources/` (Rawflow.app), else the source tree this binary was built from.
pub fn presets_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("RAWFLOW_PRESETS_DIR") {
        return PathBuf::from(d);
    }
    let beside_exe = std::env::current_exe().ok().and_then(|exe| {
        let bin = exe.parent()?.to_path_buf();
        [bin.join("presets"), bin.join("../Resources/presets")]
            .into_iter()
            .find(|d| d.is_dir())
    });
    beside_exe.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"))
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
    // `parse_builtin` reads schema 1 and 2 and validates (S06 §3.5); a built-in keeps `verified`.
    let preset = preset::parse_builtin(&text).map_err(|e| vec![e.to_string()])?;
    if preset.name.trim().is_empty() {
        errs.push("name is empty".into());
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

/// Preset id → content fingerprint (`preset::fingerprint`, S06 §2.6) of the preset and its LUT bytes.
/// Runs on every shoot open, so a file that does not parse is skipped, not reported.
pub fn fingerprints() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for f in preset_files(&presets_dir()) {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(p) = preset::parse_builtin(&text) else {
            continue;
        };
        let lut = p
            .lut
            .as_ref()
            .and_then(|l| std::fs::read(f.parent().unwrap_or(Path::new(".")).join(&l.file)).ok());
        let fp = preset::fingerprint(&p, lut.as_deref());
        out.insert(p.id, fp);
    }
    // User presets (S06 §2.4); a built-in id is never replaced. An unreadable LUT leaves the preset out.
    let user = preset::user_dir();
    for f in preset::read_user_folder() {
        let preset::UserKind::Ok(p) = f.kind else {
            continue;
        };
        if out.contains_key(&p.id) {
            continue;
        }
        let lut = match &p.lut {
            Some(l) => match std::fs::read(user.join(&l.file)) {
                Ok(b) => Some(b),
                Err(_) => continue,
            },
            None => None,
        };
        out.insert(p.id.clone(), preset::fingerprint(&p, lut.as_deref()));
    }
    out
}

/// The ids of the bundled presets: every file of the built-in folder that reads, which reserves its id
/// (S06 §2.4).
pub(crate) fn builtin_ids() -> std::collections::HashSet<String> {
    preset_files(&presets_dir())
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|t| preset::parse_builtin(&t).ok())
        .map(|p| p.id)
        .collect()
}

/// Every valid bundled preset, by id.
pub fn load_builtin() -> BTreeMap<String, Look> {
    let dir = presets_dir();
    let tm = trademark_words(&dir);
    preset_files(&dir)
        .iter()
        .filter_map(|f| load_checked(f, &tm).ok())
        .map(|l| (l.preset.id.clone(), l))
        .collect()
}

/// Every valid bundled preset and every valid user preset (`<data_dir>/presets`), by id. A built-in
/// wins an id clash; the clashing user file is the `E_PRESET_RESERVED_ID` row of `preset::list`.
pub fn load_all() -> BTreeMap<String, Look> {
    let mut all = load_builtin();
    let user = preset::user_dir();
    for f in preset::read_user_folder() {
        let preset::UserKind::Ok(p) = f.kind else {
            continue;
        };
        if all.contains_key(&p.id) {
            continue;
        }
        let lut = match &p.lut {
            Some(l) => match Lut::load(&user.join(&l.file)) {
                Ok(x) => Some(x),
                Err(_) => continue,
            },
            None => None,
        };
        all.insert(p.id.clone(), Look { preset: *p, lut });
    }
    all
}

/// Which folders were read and how they looked: the built-in and user folders, and the modification times
/// of the user folder and its `luts/`, so an install by another process shows in a running one.
type Key = (PathBuf, PathBuf, [Option<std::time::SystemTime>; 2]);
type Loaded = (Key, std::sync::Arc<BTreeMap<String, Look>>);
static CACHE: std::sync::Mutex<Option<Loaded>> = std::sync::Mutex::new(None);

fn cache_key() -> Key {
    let user = preset::user_dir();
    let stamp = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let times = [stamp(&user), stamp(&user.join("luts"))];
    (presets_dir(), user, times)
}

/// `load_all`, read once per folder state (see `Key`) and kept for the process (an empty result is not
/// kept). Installing, updating or deleting a preset calls `invalidate`.
pub fn cached() -> std::sync::Arc<BTreeMap<String, Look>> {
    let key = cache_key();
    let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((k, all)) = c.as_ref() {
        if *k == key {
            return all.clone();
        }
    }
    let all = std::sync::Arc::new(load_all());
    *c = (!all.is_empty()).then(|| (key, all.clone()));
    all
}

type Fingerprints = std::sync::Arc<std::collections::HashMap<String, String>>;
static FP_CACHE: std::sync::Mutex<Option<(Key, Fingerprints)>> = std::sync::Mutex::new(None);

/// `fingerprints`, read once per folder state (the key of `cached`) and kept for the process (an
/// empty result is not kept). The library list and edited thumbnails call it per query and per
/// tile, where re-reading every preset and LUT each time cost a full folder read.
pub fn fingerprints_cached() -> Fingerprints {
    let key = cache_key();
    let mut c = FP_CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((k, fps)) = c.as_ref() {
        if *k == key {
            return fps.clone();
        }
    }
    let fps = std::sync::Arc::new(fingerprints());
    *c = (!fps.is_empty()).then(|| (key, fps.clone()));
    fps
}

/// Forget the cached presets and fingerprints; the next `cached` or `fingerprints_cached` call
/// reads the folder again.
pub fn invalidate() {
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *FP_CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Whether a preset can be used (S06 §3.5).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum PresetState {
    Ok,
    NeedsNewer,
    Problem(String),
}

/// One row of the Edit panel's preset list (S06 §3.5).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PresetEntry {
    /// The `id@version` form the edit documents use.
    pub id: String,
    pub name: String,
    pub version: String,
    /// The category's kebab-case id (S06 §3.1).
    pub category: String,
    pub builtin: bool,
    pub has_lut: bool,
    pub state: PresetState,
}

/// The Look panel's shelf names, the rows to show and the preset the photo uses.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PresetShelves {
    pub shelves: Vec<String>,
    pub shown: Vec<PresetEntry>,
    /// The `id` of the entry the photo's preset names, in any version.
    pub active: Option<String>,
}

fn bare(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}

/// The Look panel's shelves, search and active preset (`favourites` and `hidden` hold bare ids). The neutral look
/// (`DEFAULT_PRESET`) comes first among the shown presets, the way back from any other look; the rest keep their order.
pub fn shelf_query(
    entries: &[PresetEntry],
    favourites: &[String],
    hidden: &[String],
    shelf: &str,
    query: &str,
    doc_preset: Option<&str>,
) -> PresetShelves {
    let is_fav = |e: &PresetEntry| favourites.iter().any(|f| f == bare(&e.id));
    let usable: Vec<&PresetEntry> = entries
        .iter()
        .filter(|e| !hidden.iter().any(|h| h == bare(&e.id)))
        .collect();
    let mut shelves = vec!["All".to_string()];
    if usable.iter().any(|e| is_fav(e)) {
        shelves.push("Favourites".to_string());
    }
    for e in &usable {
        let name = preset::category_name(&e.category);
        if !shelves.contains(&name) {
            shelves.push(name);
        }
    }
    let q = query.trim().to_lowercase();
    let mut shown: Vec<PresetEntry> = usable
        .into_iter()
        .filter(|e| match shelf {
            "Favourites" => is_fav(e),
            "All" => true,
            s if shelves.iter().any(|n| n == s) => preset::category_name(&e.category) == s,
            _ => true,
        })
        .filter(|e| {
            q.is_empty()
                || e.name.to_lowercase().contains(&q)
                || preset::category_name(&e.category)
                    .to_lowercase()
                    .contains(&q)
        })
        .cloned()
        .collect();
    shown.sort_by_key(|e| bare(&e.id) != DEFAULT_PRESET); // stable
    let active = doc_preset.and_then(|d| {
        entries
            .iter()
            .find(|e| e.id == d || bare(&e.id) == bare(d))
            .map(|e| e.id.clone())
    });
    PresetShelves {
        shelves,
        shown,
        active,
    }
}

/// Every bundled preset, a file that fails to load as a `Problem` entry (S06 §3.5).
pub fn list() -> Vec<PresetEntry> {
    let dir = presets_dir();
    let tm = trademark_words(&dir);
    let mut seen = std::collections::HashSet::new();
    preset_files(&dir)
        .iter()
        .map(|f| {
            let file = f
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // A problem row: the file name is its id, never a preset id.
            let problem = |name: String, version: String, state: PresetState| PresetEntry {
                id: file.clone(),
                name,
                version,
                category: String::new(),
                builtin: true,
                has_lut: false,
                state,
            };
            let newer = std::fs::read(f)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v.get("schema").and_then(|s| s.as_u64()))
                .is_some_and(|s| s > 3);
            if newer {
                return problem(file.clone(), String::new(), PresetState::NeedsNewer);
            }
            match load_checked(f, &tm) {
                Ok(l) if seen.insert(l.preset.id.clone()) => PresetEntry {
                    id: l.preset.key(),
                    name: l.preset.name.clone(),
                    version: l.preset.version.clone(),
                    category: l.preset.category.id().to_string(),
                    builtin: true,
                    has_lut: l.lut.is_some(),
                    state: PresetState::Ok,
                },
                Ok(l) => problem(
                    l.preset.name,
                    l.preset.version,
                    PresetState::Problem("E_PRESET_INVALID".to_string()),
                ),
                Err(_) => problem(
                    file.clone(),
                    String::new(),
                    PresetState::Problem("E_PRESET_INVALID".to_string()),
                ),
            }
        })
        .collect()
}

pub fn find(id: &str) -> Result<Look, String> {
    find_in(&load_all(), id).cloned()
}

/// `find` in a set already loaded: accepts `id` or the stored `id@version` key.
pub fn find_in<'a>(looks: &'a BTreeMap<String, Look>, id: &str) -> Result<&'a Look, String> {
    let id = id.split('@').next().unwrap_or(id);
    looks
        .get(id)
        .ok_or_else(|| format!("no valid preset {id:?} in {}", presets_dir().display()))
}

/// S02-A36: `Err(RenderError::LutMissing(path))` when the preset `id` exists under `presets_dir()` and names a LUT
/// file that does not exist; `Ok(())` otherwise (no such preset, no LUT, or the LUT exists).
pub fn check_lut(id: &str) -> Result<(), crate::render::RenderError> {
    for f in preset_files(&presets_dir()) {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(p) = preset::parse_builtin(&text) else {
            continue;
        };
        if p.id != id {
            continue;
        }
        let Some(lut) = &p.lut else {
            return Ok(());
        };
        let lp = f.parent().unwrap_or(Path::new(".")).join(&lut.file);
        if lp.exists() {
            return Ok(());
        }
        return Err(crate::render::RenderError::LutMissing(
            lp.display().to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    use super::PRESETS_ENV_LOCK as LOCK;

    fn entry(id: &str, name: &str, category: &str) -> PresetEntry {
        PresetEntry {
            id: id.to_string(),
            name: name.to_string(),
            version: String::new(),
            category: category.to_string(),
            builtin: true,
            has_lut: false,
            state: PresetState::Ok,
        }
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn shelves_follow_list_order_and_favourites_need_a_usable_one() {
        let es = [
            entry("a@1.0.0", "Alpha", "vintage"),
            entry("b@1.0.0", "Beta", "black-and-white"),
            entry("c@1.0.0", "Gamma", ""),
            entry("d@1.0.0", "Delta", "vintage"),
        ];
        let r = shelf_query(&es, &[], &[], "All", "", None);
        assert_eq!(r.shelves, ["All", "Vintage", "Black & white", "Utility"]);
        assert_eq!(r.shown.len(), 4);
        // a favourite that is hidden does not make the shelf
        let r = shelf_query(&es, &strs(&["b"]), &strs(&["b"]), "All", "", None);
        assert_eq!(r.shelves, ["All", "Vintage", "Utility"]);
        assert!(r.shown.iter().all(|e| e.id != "b@1.0.0"));
        let r = shelf_query(&es, &strs(&["d"]), &[], "Favourites", "", None);
        assert_eq!(r.shelves[1], "Favourites");
        assert_eq!(r.shown.len(), 1);
        assert_eq!(r.shown[0].id, "d@1.0.0");
        let r = shelf_query(&es, &[], &[], "Vintage", "", None);
        assert_eq!(r.shown.len(), 2);
        // Favourites with no favourite shows nothing (as the panel does); an unknown shelf shows all
        assert!(shelf_query(&es, &[], &[], "Favourites", "", None)
            .shown
            .is_empty());
        assert_eq!(shelf_query(&es, &[], &[], "Nope", "", None).shown.len(), 4);
    }

    #[test]
    fn query_matches_name_and_category_name_and_active_ignores_version() {
        let es = [
            entry("x@1.0.0", "Warm Glow", "black-and-white"),
            entry("y@1.0.0", "Plain", "night"),
        ];
        let r = shelf_query(&es, &[], &[], "All", "  WARM ", Some("x@2.0.0"));
        assert_eq!(r.shown.len(), 1);
        assert_eq!(r.active.as_deref(), Some("x@1.0.0"));
        let r = shelf_query(&es, &[], &[], "All", "black &", Some("z@1.0.0"));
        assert_eq!(r.shown[0].id, "x@1.0.0");
        assert_eq!(r.active, None);
    }

    /// S06-A83
    #[test]
    fn the_neutral_look_is_shown_first_and_moves_nothing_else() {
        let es = [
            entry("a@1.0.0", "Alpha Natural", "vintage"),
            entry("b@1.0.0", "Beta", "night"),
            entry("true-natural@1.0.1", "True Natural", "utility"),
            entry("z@1.0.0", "Zeta", "utility"),
        ];
        let ids = |r: PresetShelves| -> Vec<String> {
            r.shown.iter().map(|e| bare(&e.id).to_string()).collect()
        };
        let r = shelf_query(&es, &[], &[], "All", "", None);
        assert_eq!(r.shelves, ["All", "Vintage", "Night", "Utility"]);
        assert_eq!(ids(r), ["true-natural", "a", "b", "z"]);
        let r = shelf_query(&es, &[], &[], "All", "natural", None);
        assert_eq!(ids(r), ["true-natural", "a"]);
        let r = shelf_query(&es, &[], &[], "Night", "", None);
        assert_eq!(ids(r), ["b"]);
        let r = shelf_query(&es, &[], &strs(&["true-natural"]), "All", "", None);
        assert_eq!(ids(r), ["a", "b", "z"]);
        // The bundled folder has it, so the first card is the neutral look.
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let r = shelf_query(&list(), &[], &[], "All", "", None);
        assert_eq!(bare(&r.shown[0].id), DEFAULT_PRESET);
        assert_eq!(r.shown.len(), list().len());
    }

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bad-presets")
    }

    #[test]
    fn check_lut_reports_only_a_missing_lut_file() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rawflow-check-lut-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stub = |id: &str, lut: &str| {
            format!(
                r#"{{"schema":2,"id":"{id}","name":"Stub","version":"1.0.0",{lut}"attribution":{{"authors":[{{"name":"x"}}]}}}}"#
            )
        };
        std::fs::write(
            dir.join("missing-lut.json"),
            stub(
                "missing-lut",
                r#""lut":{"file":"gone.cube","input_space":"srgb_display","strength":1},"#,
            ),
        )
        .unwrap();
        std::fs::write(dir.join("no-lut.json"), stub("no-lut", "")).unwrap();
        let old = std::env::var_os("RAWFLOW_PRESETS_DIR");
        std::env::set_var("RAWFLOW_PRESETS_DIR", &dir);
        let missing = check_lut("missing-lut");
        let without = check_lut("no-lut");
        let unknown = check_lut("no-such-preset");
        match old {
            Some(v) => std::env::set_var("RAWFLOW_PRESETS_DIR", v),
            None => std::env::remove_var("RAWFLOW_PRESETS_DIR"),
        }
        let _ = std::fs::remove_dir_all(&dir);
        let err = missing.unwrap_err();
        assert_eq!(err.code(), "E_LUT_MISSING");
        assert!(without.is_ok());
        assert!(unknown.is_ok());
    }

    #[test]
    fn list_gives_bundled_ok_and_bad_files_as_problems() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bundled = list();
        assert_eq!(bundled.len(), preset_files(&presets_dir()).len());
        let tn = bundled.iter().find(|e| e.id.starts_with("true-natural@"));
        assert!(
            tn.is_some_and(|e| e.builtin && e.state == PresetState::Ok && !e.version.is_empty())
        );
        assert!(bundled.iter().all(|e| e.state == PresetState::Ok));
        let old = std::env::var_os("RAWFLOW_PRESETS_DIR");
        std::env::set_var("RAWFLOW_PRESETS_DIR", fixtures());
        let bad = list();
        let dir = std::env::temp_dir().join(format!("rawflow-list-newer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("future.json"), r#"{"schema":4,"id":"future"}"#).unwrap();
        std::env::set_var("RAWFLOW_PRESETS_DIR", &dir);
        let newer = list();
        match old {
            Some(v) => std::env::set_var("RAWFLOW_PRESETS_DIR", v),
            None => std::env::remove_var("RAWFLOW_PRESETS_DIR"),
        }
        let _ = std::fs::remove_dir_all(&dir);
        let problem = PresetState::Problem("E_PRESET_INVALID".into());
        let e = bad.iter().find(|e| e.id == "bad-id.json").unwrap();
        assert_eq!(e.state, problem);
        // The second file with a duplicate id is a problem row named by its file.
        let dup = bad.iter().find(|e| e.id == "dup-b.json").unwrap();
        assert_eq!(dup.state, problem);
        assert!(bad
            .iter()
            .any(|e| e.id.starts_with("dup@") && e.state == PresetState::Ok));
        assert!(bad
            .iter()
            .all(|e| e.state == PresetState::Ok || e.id.ends_with(".json")));
        assert_eq!(newer.len(), 1);
        assert_eq!(newer[0].id, "future.json");
        assert_eq!(newer[0].state, PresetState::NeedsNewer);
    }

    /// Exit criterion: every bad fixture is rejected for its reason; bundled presets all pass.
    #[test]
    fn rejects_each_bad_fixture_and_accepts_bundled() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
