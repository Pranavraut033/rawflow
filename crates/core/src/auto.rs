// SPDX-License-Identifier: GPL-3.0-or-later
//! `look auto`: pick a preset per photo from EXIF facts + CLIP scene, with a human reason
//! (SPEC §3 "Dynamic apply" levels 1–2; P3). Rules are data in `presets/rules.json`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{EditDoc, EditError, Loaded};
use crate::library::{Library, Origin, PhotoState, StateDoc};
use crate::look::{AutoWb, NormalizeEdit};
use crate::render::{Look, RenderError};
use crate::workflow::AutoError;
use rawler::decoders::RawDecodeParams;
use rawler::rawsource::RawSource;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

mod reason;
pub use reason::{reason_parts, FRAGMENTS};

/// What we know about one photo before choosing a look.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Facts {
    pub iso: Option<u32>,
    pub shutter_s: Option<f64>,
    pub aperture: Option<f64>,
    pub focal_mm: Option<f64>,
    pub flash: bool,
    /// Local hour from DateTimeOriginal (camera clock).
    pub hour: Option<u32>,
    pub lens: Option<String>,
}

/// Read EXIF facts and the embedded preview (for CLIP) from an ARW.
pub fn read_facts(arw: &Path) -> Result<(Facts, Option<image::DynamicImage>), String> {
    read_facts_typed(arw).map_err(|e| e.to_string())
}

/// `read_facts` with the S02 code of a failure: rawler's errors classified by `render::raw_err`,
/// a file that cannot be opened `E_RENDER_IO`, a JPEG, PNG or TIFF `E_DECODE_UNSUPPORTED` (no RAW metadata).
pub(crate) fn read_facts_typed(
    arw: &Path,
) -> Result<(Facts, Option<image::DynamicImage>), RenderError> {
    if crate::render::is_raster(arw) {
        return Err(RenderError::DecodeUnsupported);
    }
    let src = RawSource::new(arw).map_err(|e| RenderError::Io(e.to_string()))?;
    let dec = rawler::get_decoder(&src).map_err(crate::render::raw_err)?;
    let params = RawDecodeParams::default();
    let md = dec
        .raw_metadata(&src, &params)
        .map_err(crate::render::raw_err)?;
    let e = &md.exif;
    let rat = |r: Option<rawler::formats::tiff::Rational>| {
        r.filter(|r| r.d != 0).map(|r| r.n as f64 / r.d as f64)
    };
    let facts = Facts {
        iso: e.iso_speed.or(e.iso_speed_ratings.map(u32::from)),
        shutter_s: rat(e.exposure_time),
        aperture: rat(e.fnumber),
        focal_mm: rat(e.focal_length),
        flash: e.flash.is_some_and(|f| f & 1 == 1),
        hour: e
            .date_time_original
            .as_deref()
            .and_then(|d| d.get(11..13))
            .and_then(|h| h.parse().ok()),
        lens: e.lens_model.clone(),
    };
    // The embedded preview is stored unrotated; CLIP must see it upright.
    let preview =
        dec.preview_image(&src, &params)
            .ok()
            .flatten()
            .map(|p| match e.orientation.unwrap_or(1) {
                3 => p.rotate180(),
                6 => p.rotate90(),
                8 => p.rotate270(),
                _ => p,
            });
    Ok((facts, preview))
}

// ---------- rules file ----------

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub schema: u32,
    /// Scene must reach `min_p` and beat the runner-up by `min_margin`, else scene = none.
    pub scene_min_p: f32,
    pub scene_min_margin: f32,
    /// First match picks the preset. The last rule should match everything (fallback).
    pub rules: Vec<Rule>,
    /// Every matching modifier then adjusts the result.
    #[serde(default)]
    pub modifiers: Vec<Modifier>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cond {
    /// Any of these scenes ("none" = no confident scene).
    #[serde(default)]
    pub scene: Vec<String>,
    pub iso_min: Option<u32>,
    pub iso_max: Option<u32>,
    pub shutter_min_s: Option<f64>,
    pub focal_min_mm: Option<f64>,
    pub focal_max_mm: Option<f64>,
    pub flash: Option<bool>,
    pub hour_min: Option<u32>,
    pub hour_max: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(rename = "if", default)]
    pub cond: Cond,
    pub preset: String,
    #[serde(default = "one")]
    pub strength: f64,
    #[serde(default)]
    pub exposure_target_ev: f64,
    #[serde(default)]
    pub auto_wb: Option<AutoWb>,
    /// Reason fragment, e.g. "sunset scene".
    pub why: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    #[serde(rename = "if", default)]
    pub cond: Cond,
    #[serde(default = "one")]
    pub strength_scale: f64,
    #[serde(default)]
    pub exposure_target_ev: f64,
    #[serde(default)]
    pub auto_wb: Option<AutoWb>,
    /// Check for people darker than the frame and lift them (needs the subject model).
    #[serde(default)]
    pub subject_lift: bool,
    #[serde(default)]
    pub why: String,
}

fn one() -> f64 {
    1.0
}

impl Rules {
    pub fn load() -> Result<Self, String> {
        Self::load_with(&crate::presets::load_all())
    }

    /// `load` against a preset set the caller already holds (once per run, not once per photo).
    pub fn load_with(presets: &BTreeMap<String, Look>) -> Result<Self, String> {
        let p = crate::presets::presets_dir().join("rules.json");
        let r: Rules = serde_json::from_str(
            &std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?,
        )
        .map_err(|e| format!("{}: {e}", p.display()))?;
        r.check_with(presets)?;
        Ok(r)
    }

    /// Structural checks (presets exist, fallback present, ranges).
    pub fn check(&self) -> Result<(), String> {
        self.check_with(&crate::presets::load_all())
    }

    /// `check` against a preset set the caller already holds.
    pub fn check_with(&self, presets: &BTreeMap<String, Look>) -> Result<(), String> {
        let mut errs = Vec::new();
        if self.schema != 1 {
            errs.push("schema must be 1".to_string());
        }
        for r in &self.rules {
            if !presets.contains_key(&r.preset) {
                errs.push(format!("rule {:?}: unknown preset {}", r.why, r.preset));
            }
            if !(0.0..=1.5).contains(&r.strength) {
                errs.push(format!("rule {:?}: strength out of range", r.why));
            }
        }
        match self.rules.last() {
            Some(r) if r.cond.is_empty() => {}
            _ => errs.push("the last rule must have an empty `if` (fallback)".into()),
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs.join("; "))
        }
    }
}

impl Cond {
    fn is_empty(&self) -> bool {
        self.scene.is_empty()
            && self.iso_min.is_none()
            && self.iso_max.is_none()
            && self.shutter_min_s.is_none()
            && self.focal_min_mm.is_none()
            && self.focal_max_mm.is_none()
            && self.flash.is_none()
            && self.hour_min.is_none()
            && self.hour_max.is_none()
    }

    fn matches(&self, f: &Facts, scene: &str) -> bool {
        let ge = |v: Option<f64>, min: Option<f64>| min.is_none_or(|m| v.is_some_and(|v| v >= m));
        let le = |v: Option<f64>, max: Option<f64>| max.is_none_or(|m| v.is_some_and(|v| v <= m));
        (self.scene.is_empty() || self.scene.iter().any(|s| s == scene))
            && ge(f.iso.map(f64::from), self.iso_min.map(f64::from))
            && le(f.iso.map(f64::from), self.iso_max.map(f64::from))
            && ge(f.shutter_s, self.shutter_min_s)
            && ge(f.focal_mm, self.focal_min_mm)
            && le(f.focal_mm, self.focal_max_mm)
            && self.flash.is_none_or(|x| x == f.flash)
            && ge(f.hour.map(f64::from), self.hour_min.map(f64::from))
            && le(f.hour.map(f64::from), self.hour_max.map(f64::from))
    }
}

/// The preset set (`presets::cached`, read once per folder state), held for a whole `look auto` run: the rules check, the display names
/// `decide` needs and the stored `id@version` key of a chosen preset all read from it.
pub struct Catalog {
    looks: std::sync::Arc<BTreeMap<String, Look>>,
    names: BTreeMap<String, String>,
}

impl Catalog {
    pub fn load() -> Self {
        let looks = crate::presets::cached();
        let names = looks
            .iter()
            .map(|(k, l)| (k.clone(), l.preset.name.clone()))
            .collect();
        Self { looks, names }
    }

    pub fn rules(&self) -> Result<Rules, String> {
        Rules::load_with(&self.looks)
    }

    /// Preset id → display name.
    pub fn names(&self) -> &BTreeMap<String, String> {
        &self.names
    }

    /// The `id@version` key `presets::find(id)` would give; accepts `id` or a stored key.
    pub fn key(&self, id: &str) -> Result<String, String> {
        crate::presets::find_in(&self.looks, id).map(|l| l.preset.key())
    }
}

/// Which models a `look auto` run uses (none without the `clip` feature or `no_clip`). The models
/// themselves live in the process-wide pools (`mem::SCENE`, `mem::SUBJECT`): loaded on the first
/// run and borrowed per photo, so a second run (the app's Auto button) loads nothing.
pub struct Models {
    #[cfg(feature = "clip")]
    scene: bool,
    #[cfg(feature = "clip")]
    subject: bool,
}

impl Models {
    pub fn load(no_clip: bool) -> Result<Self, String> {
        #[cfg(feature = "clip")]
        {
            // Borrow each once now, so a model that will not load is an error here, as before.
            let scene = !no_clip && crate::scene::model_present();
            if scene {
                drop(crate::mem::SCENE.get(crate::scene::SceneModel::load)?);
            }
            let subject = !no_clip && crate::subject::model_present();
            if subject {
                drop(crate::mem::SUBJECT.get(crate::subject::SubjectModel::load)?);
            }
            Ok(Self { scene, subject })
        }
        #[cfg(not(feature = "clip"))]
        {
            let _ = no_clip;
            Ok(Self {})
        }
    }

    /// Whether scene detection is on for this run.
    pub fn scene_on(&self) -> bool {
        #[cfg(feature = "clip")]
        {
            self.scene
        }
        #[cfg(not(feature = "clip"))]
        {
            false
        }
    }

    #[cfg(feature = "clip")]
    fn scene_scores(
        &mut self,
        preview: Option<&image::DynamicImage>,
    ) -> Result<Option<BTreeMap<String, f32>>, String> {
        match preview {
            Some(img) if self.scene => Ok(Some(
                crate::mem::SCENE
                    .get(crate::scene::SceneModel::load)?
                    .scores(img)?,
            )),
            _ => Ok(None),
        }
    }

    #[cfg(not(feature = "clip"))]
    fn scene_scores(
        &mut self,
        _: Option<&image::DynamicImage>,
    ) -> Result<Option<BTreeMap<String, f32>>, String> {
        Ok(None)
    }

    /// Subject lift estimate from the embedded preview (sRGB): mask + linearised luminance on 320².
    #[cfg(feature = "clip")]
    fn subject_ev(&mut self, preview: Option<&image::DynamicImage>) -> Result<Option<f32>, String> {
        use crate::subject::{lift_ev, stats, SIZE};
        let (true, Some(img)) = (self.subject, preview) else {
            return Ok(None);
        };
        let rgb = img.to_rgb8();
        let small = image::imageops::resize(
            &rgb,
            SIZE as u32,
            SIZE as u32,
            image::imageops::FilterType::Triangle,
        );
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let lum: Vec<f32> = small
            .pixels()
            .map(|p| 0.2126 * lin(p.0[0]) + 0.7152 * lin(p.0[1]) + 0.0722 * lin(p.0[2]))
            .collect();
        let mask = crate::mem::SUBJECT
            .get(crate::subject::SubjectModel::load)?
            .mask(&rgb)?;
        Ok(Some(stats(&mask, &lum).map_or(0.0, |s| lift_ev(&s))))
    }

    #[cfg(not(feature = "clip"))]
    fn subject_ev(&mut self, _: Option<&image::DynamicImage>) -> Result<Option<f32>, String> {
        Ok(None)
    }
}

/// What `apply` decided for one photo (the fields `look auto --json` prints per photo).
#[derive(Debug, Clone, Serialize)]
pub struct Decided {
    pub preset: String,
    pub strength: f64,
    pub scene: String,
    pub scene_p: Option<f32>,
    pub top: Vec<(String, f32)>,
    pub facts: Facts,
    pub reason: String,
}

/// Decide the look of one photo and store it (`origin = auto`: `look_source`, `reason`, preset,
/// strength, normalize). `Ok(None)` = skipped because the look was chosen by hand and `force` is
/// off. The photo counts as decided only when the library write succeeded.
pub fn apply(
    lib: &Library,
    hash: &str,
    catalog: &Catalog,
    rules: &Rules,
    models: &mut Models,
    force: bool,
) -> Result<Option<Decided>, String> {
    let (st, cursor) = lib.state_and_cursor(hash).map_err(|e| e.to_string())?;
    if st.look_source == "manual" && !force {
        return Ok(None);
    }
    let c = compute(&st, cursor, catalog, rules, models).map_err(|e| e.to_string())?;
    lib.commit(hash, &c.doc, Origin::Auto, Some(&c.decided.reason))
        .map_err(|e| e.to_string())?;
    Ok(Some(c.decided))
}

/// The auto-look of one photo, not stored: what `apply` would commit.
pub(crate) struct Computed {
    pub decided: Decided,
    /// The photo's document with `preset`, `strength` and `normalize` set; its ops kept.
    pub doc: EditDoc,
    /// The cursor `seq` the document was computed at (`Some(0)` = no history yet).
    pub expect_cursor: Option<u64>,
}

/// Decide the look of one photo from `st` (read with `Library::state_and_cursor`). Writes nothing.
pub(crate) fn compute(
    st: &PhotoState,
    cursor: Option<u64>,
    catalog: &Catalog,
    rules: &Rules,
    models: &mut Models,
) -> Result<Computed, AutoError> {
    let mut doc = match &st.document {
        StateDoc::Current(c) => c.clone(),
        StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v: *v }.into()),
        StateDoc::Unreadable { .. } => return Err(EditError::DocParse.into()),
    };
    let file = st
        .paths
        .iter()
        .find(|p| p.exists())
        .ok_or_else(|| RenderError::Io("the original is not on disk".to_string()))?;
    let (facts, preview) = read_facts_typed(file)?;
    // A model that fails on this photo means rules only for it, as a missing model does.
    let scores = models.scene_scores(preview.as_ref()).unwrap_or(None);
    #[cfg_attr(not(feature = "clip"), allow(unused_mut))]
    let mut d = decide(rules, &facts, scores.as_ref(), &catalog.names);
    #[cfg_attr(not(feature = "clip"), allow(unused_mut))]
    let mut norm = d.normalize.clone();
    if d.wants_subject {
        if let Some(ev) = models.subject_ev(preview.as_ref()).unwrap_or(None) {
            if ev > 0.05 {
                norm.subject_lift = Some((ev as f64 * 10.0).round() / 10.0);
                let note = format!(", people in shadow lifted ~+{ev:.1} EV");
                d.reason = match d.reason.find(" · ") {
                    Some(k) => format!(
                        "{}{note}{}",
                        d.reason.get(..k).unwrap_or_default(),
                        d.reason.get(k..).unwrap_or_default()
                    ),
                    None => d.reason + &note,
                };
            }
        }
    }
    // The strength and normalize of a v1 document, taken through the v1 → v2 path of `parse`.
    let v1 = crate::look::EditDoc {
        strength: Some(d.strength),
        normalize: Some(norm),
        ..Default::default()
    };
    let chosen = match EditDoc::parse(&v1.to_json())? {
        Loaded::Current(c) => c,
        Loaded::Newer { v, .. } => return Err(EditError::DocNewer { v }.into()),
    };
    doc.strength = chosen.strength;
    doc.normalize = chosen.normalize;
    doc.preset = Some(
        catalog
            .key(&d.preset)
            .map_err(|_| EditError::PresetMissing {
                r#ref: d.preset.clone(),
            })?,
    );
    let mut top: Vec<(String, f32)> = scores.unwrap_or_default().into_iter().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(3);
    Ok(Computed {
        decided: Decided {
            preset: d.preset,
            strength: d.strength,
            scene: d.scene,
            scene_p: d.scene_p,
            top,
            facts,
            reason: d.reason,
        },
        doc,
        expect_cursor: Some(cursor.unwrap_or(0)),
    })
}

/// `look set`: the preset (and, when given, the strength 0 to 1.5) of every photo, stored with
/// `origin = preset` so `look_source` is `manual`. Everything is checked before the first write.
/// Returns the stored `id@version` key.
pub fn set_looks(
    lib: &Library,
    catalog: &Catalog,
    hashes: &[String],
    preset: &str,
    strength: Option<f64>,
) -> Result<String, EditError> {
    let key = catalog.key(preset).map_err(|_| EditError::PresetMissing {
        r#ref: preset.to_string(),
    })?;
    if strength.is_some_and(|s| !(0.0..=1.5).contains(&s)) {
        return Err(EditError::Arg {
            name: "strength".into(),
            why: "must be between 0 and 1.5".into(),
        });
    }
    let id = key.split('@').next().unwrap_or(&key);
    let name = catalog.names.get(id).map_or(id, String::as_str);
    let reason = format!("{name} — chosen by you");
    let mut docs = Vec::new();
    for h in hashes {
        let doc = match lib.state(h)?.document {
            StateDoc::Current(c) => c,
            StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v }),
            StateDoc::Unreadable { .. } => return Err(EditError::DocParse),
        };
        docs.push(doc);
    }
    for (h, mut doc) in hashes.iter().zip(docs) {
        doc.preset = Some(key.clone());
        if strength.is_some() {
            doc.strength = strength;
        }
        lib.commit(h, &doc, Origin::Preset, Some(&reason))?;
    }
    Ok(key)
}

/// Photos per chosen preset and per scene, for the summary of a run.
pub fn tally(decided: &[Decided]) -> (BTreeMap<String, u32>, BTreeMap<String, u32>) {
    let (mut by_preset, mut by_scene) = (BTreeMap::new(), BTreeMap::new());
    for d in decided {
        *by_preset.entry(d.preset.clone()).or_default() += 1;
        *by_scene.entry(d.scene.clone()).or_default() += 1;
    }
    (by_preset, by_scene)
}

/// The chosen look for one photo.
#[derive(Debug, Clone, Serialize)]
pub struct Decision {
    pub preset: String,
    pub preset_name: String,
    pub strength: f64,
    pub normalize: NormalizeEdit,
    pub scene: String,
    pub scene_p: Option<f32>,
    pub reason: String,
    /// A modifier asked for the subject check; the caller runs it (it needs the model + preview).
    pub wants_subject: bool,
}

/// Apply rules. `scores` is None when CLIP is unavailable (rules-only, said in the reason).
pub fn decide(
    rules: &Rules,
    facts: &Facts,
    scores: Option<&BTreeMap<String, f32>>,
    names: &BTreeMap<String, String>,
) -> Decision {
    let picked =
        scores.and_then(|s| crate::scene::pick(s, rules.scene_min_p, rules.scene_min_margin));
    let scene = picked.as_ref().map_or("none".to_string(), |p| p.0.clone());
    // `check` guarantees a last rule that matches everything; this stands in for it only when
    // `rules` was built by hand with none.
    let none = Rule {
        cond: Cond::default(),
        preset: "true-natural".to_string(),
        strength: 1.0,
        exposure_target_ev: 0.0,
        auto_wb: None,
        why: "{scene}".to_string(),
    };
    let rule = rules
        .rules
        .iter()
        .find(|r| r.cond.matches(facts, &scene))
        .or_else(|| rules.rules.last())
        .unwrap_or(&none);
    let mut strength = rule.strength;
    let mut target = rule.exposure_target_ev;
    let mut wb = rule.auto_wb;
    let mut whys = vec![match &picked {
        Some((s, p)) if rule.why.contains("{scene}") => rule.why.replace(
            "{scene}",
            &format!("{} ({:.0}%)", s.replace('_', " "), p * 100.0),
        ),
        Some((_, p)) => format!("{} ({:.0}%)", rule.why, p * 100.0),
        None => rule.why.replace("{scene}", "no clear scene"),
    }];
    let mut wants_subject = false;
    for m in rules
        .modifiers
        .iter()
        .filter(|m| m.cond.matches(facts, &scene))
    {
        strength *= m.strength_scale;
        target += m.exposure_target_ev;
        wb = m.auto_wb.or(wb);
        wants_subject |= m.subject_lift;
        if !m.why.is_empty() {
            whys.push(m.why.clone());
        }
    }
    if scores.is_none() {
        whys.push("scene detection off (rules only)".into());
    }
    let mut ex = Vec::new();
    if let Some(f) = facts.focal_mm {
        ex.push(format!("{f:.0} mm"));
    }
    if let Some(i) = facts.iso {
        ex.push(format!("ISO {i}"));
    }
    strength = strength.clamp(0.0, 1.5);
    let name = names
        .get(&rule.preset)
        .cloned()
        .unwrap_or_else(|| rule.preset.clone());
    let reason = format!(
        "{name} {:.0}% — {}{}",
        strength * 100.0,
        whys.join(", "),
        if ex.is_empty() {
            String::new()
        } else {
            format!(" · {}", ex.join(", "))
        }
    );
    Decision {
        preset: rule.preset.clone(),
        preset_name: name,
        strength,
        normalize: NormalizeEdit {
            exposure_target_ev: (target != 0.0).then_some(target),
            auto_wb: wb,
            subject_lift: None,
        },
        wants_subject,
        scene,
        scene_p: picked.map(|p| p.1),
        reason,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        serde_json::from_str(
            r#"{"schema":1,"scene_min_p":0.4,"scene_min_margin":0.1,
            "rules":[
              {"if":{"scene":["sunset"]},"preset":"golden-hour-boost","strength":0.8,"auto_wb":"off","why":"{scene}"},
              {"if":{"scene":["snow"]},"preset":"clean-bright","exposure_target_ev":1.5,"why":"{scene}"},
              {"if":{"scene":["none"],"shutter_min_s":0.066,"iso_min":1600},"preset":"night-city","why":"long exposure at high ISO"},
              {"preset":"true-natural","why":"{scene}"}],
            "modifiers":[{"if":{"iso_min":3200},"strength_scale":0.8,"why":"high ISO"}]}"#,
        )
        .unwrap()
    }

    fn s(v: &[(&str, f32)]) -> BTreeMap<String, f32> {
        v.iter().map(|(k, p)| (k.to_string(), *p)).collect()
    }

    #[test]
    fn every_photo_gets_a_reason_and_rules_apply_in_order() {
        let r = rules();
        let n = BTreeMap::new();
        let f = Facts {
            iso: Some(100),
            focal_mm: Some(35.0),
            ..Default::default()
        };
        let d = decide(&r, &f, Some(&s(&[("sunset", 0.8), ("snow", 0.1)])), &n);
        assert_eq!(
            (d.preset.as_str(), d.strength, d.normalize.auto_wb),
            ("golden-hour-boost", 0.8, Some(AutoWb::Off))
        );
        assert!(
            d.reason.contains("sunset (80%)")
                && d.reason.contains("35 mm")
                && d.reason.contains("ISO 100"),
            "{}",
            d.reason
        );

        // Not confident → none → fallback, still with a reason.
        let d = decide(&r, &f, Some(&s(&[("snow", 0.35), ("sky", 0.3)])), &n);
        assert_eq!(
            (d.preset.as_str(), d.scene.as_str()),
            ("true-natural", "none")
        );
        assert!(d.reason.contains("no clear scene"));

        // EXIF-only night rule + high-ISO modifier; rules-only mode is stated.
        let f = Facts {
            iso: Some(6400),
            shutter_s: Some(0.1),
            ..Default::default()
        };
        let d = decide(&r, &f, None, &n);
        assert_eq!(d.preset, "night-city");
        assert!((d.strength - 0.8).abs() < 1e-9);
        assert!(
            d.reason.contains("high ISO") && d.reason.contains("rules only"),
            "{}",
            d.reason
        );
        assert!(!d.reason.is_empty());
    }

    #[test]
    fn bundled_rules_are_valid() {
        let _env = crate::presets::PRESETS_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Rules::load().unwrap();
    }

    /// Two photos decided with the bundled rules: the reasons are pinned, and the preset set
    /// loaded once (`Catalog`) gives the same rules, names and keys as loading it per photo.
    #[test]
    fn two_photos_keep_their_reasons_with_one_preset_load() {
        let _env = crate::presets::PRESETS_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let day = Facts {
            iso: Some(100),
            shutter_s: Some(0.004),
            aperture: Some(5.6),
            focal_mm: Some(35.0),
            hour: Some(12),
            ..Default::default()
        };
        let night = Facts {
            iso: Some(6400),
            shutter_s: Some(0.1),
            focal_mm: Some(24.0),
            hour: Some(21),
            ..Default::default()
        };
        let per_photo = |f: &Facts| {
            let names: BTreeMap<String, String> = crate::presets::load_all()
                .into_iter()
                .map(|(k, l)| (k, l.preset.name))
                .collect();
            let d = decide(&Rules::load().unwrap(), f, None, &names);
            let key = crate::presets::find(&d.preset).unwrap().preset.key();
            (d.reason, key)
        };
        let cat = Catalog::load();
        let (rules, names) = (cat.rules().unwrap(), cat.names());
        let once = |f: &Facts| {
            let d = decide(&rules, f, None, names);
            let key = cat.key(&d.preset).unwrap();
            (d.reason, key)
        };
        let want = [
            (
                "True Natural 100% — no clear scene, scene detection off (rules only) · 35 mm, ISO 100",
                "true-natural@1.0.1",
            ),
            (
                "Night City 64% — long exposure at high ISO (likely night), softer look at high ISO, scene detection off (rules only) · 24 mm, ISO 6400",
                "night-city@1.0.1",
            ),
        ];
        for (f, (reason, key)) in [&day, &night].into_iter().zip(want) {
            assert_eq!(per_photo(f), (reason.to_string(), key.to_string()));
            assert_eq!(once(f), per_photo(f));
        }
    }
}
