// SPDX-License-Identifier: GPL-3.0-or-later
//! `look auto`: pick a preset per photo from EXIF facts + CLIP scene, with a human reason
//! (SPEC §3 "Dynamic apply" levels 1–2; P3). Rules are data in `presets/rules.json`.

use crate::look::{AutoWb, NormalizeEdit};
use rawler::decoders::RawDecodeParams;
use rawler::rawsource::RawSource;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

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
    let src = RawSource::new(arw).map_err(|e| e.to_string())?;
    let dec = rawler::get_decoder(&src).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let md = dec.raw_metadata(&src, &params).map_err(|e| e.to_string())?;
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
        let p = crate::presets::presets_dir().join("rules.json");
        let r: Rules = serde_json::from_str(
            &std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?,
        )
        .map_err(|e| format!("{}: {e}", p.display()))?;
        r.check()?;
        Ok(r)
    }

    /// Structural checks (presets exist, fallback present, ranges).
    pub fn check(&self) -> Result<(), String> {
        let presets = crate::presets::load_all();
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
    let rule = rules
        .rules
        .iter()
        .find(|r| r.cond.matches(facts, &scene))
        .unwrap_or_else(|| rules.rules.last().expect("checked"));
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
        Rules::load().unwrap();
    }
}
