// SPDX-License-Identifier: GPL-3.0-or-later
//! Fine-tune values (S10 §2.2a): for each panel field the preset-alone value (`base`), the photo's own value, the
//! value the render uses (`shown`) and what is shown when the photo's own is absent (`unset`), so a front end does
//! no preset arithmetic. Every number is read from `resolve_ops`; nothing of S01 §3.3 is restated.
use super::curve::SAMPLES;
use super::{
    edited_sections, look_for, neutral_look, own_range, panel, resolve_ops, resolve_unclamped,
    AutoWb, EditDoc, EditError, Op, SPLIT_FIELDS,
};
use crate::look::{Params, HUES};
use crate::preset::Normalize;
use crate::render::curve_samples;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a field's shown value combines the preset's and the photo's (S01 §3.3, S10 §2.2a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    /// `preset × strength + own`.
    Add,
    /// own if set, else the preset's, never scaled by strength.
    Replace,
    /// A split-tone hue: own if the photo's saturation on that side is not 0, else the preset's.
    SplitHue,
    /// `max(own, preset × clamp(strength, 0, 1))`.
    Max,
}

/// A value the front end writes together with a non-zero own value of the field (split-tone saturation → its hue).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Seed {
    pub path: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FineField {
    /// An S01 path from `PanelControl.fields`.
    pub path: String,
    pub blend: Blend,
    /// Where the preset alone puts the field at this strength (the tick). A switch is 0/1 (`max` may be fractional).
    pub base: f64,
    /// The photo's own stored value; None when absent. A switch is 0/1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub own: Option<f64>,
    /// The value the render uses: the slider position and the value text.
    pub shown: f64,
    /// `shown` when the photo's own value is absent: `base`, except 0 for a live split hue.
    pub unset: f64,
    /// own = snap(position − offset): the preset's value at this strength, before the floor at 0, for `add`; else 0.
    pub offset: f64,
    /// The range a photo's own value must stay in (`EditDoc::validate`): clamp `position − offset` to it.
    pub own_lo: f64,
    pub own_hi: f64,
    /// False when changing own would not change the render (split hue with own saturation 0; monochrome with base > 0).
    pub live: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seed: Option<Seed>,
}

/// The preset's curve per channel as `curve::SAMPLES` values (blended toward the diagonal by strength, as the
/// render does); None when the preset has no points for the channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PresetCurve {
    pub luma: Option<Vec<f32>>,
    pub r: Option<Vec<f32>>,
    pub g: Option<Vec<f32>>,
    pub b: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FineTune {
    /// The document's `id@version`; None with no preset.
    pub preset: Option<String>,
    /// The preset is not installed: bases are the neutral preset's and the controls keep working (S05-A33).
    pub preset_missing: bool,
    pub strength: f64,
    /// In `panel()` order (sections, controls, `fields`); photo-only and `curve.*` paths are left out.
    pub fields: Vec<FineField>,
    pub curve: PresetCurve,
    /// The preset LUT's strength × the document's strength; None without a LUT.
    pub lut: Option<f64>,
    /// The resolved `normalize.exposure_target_ev` (read-only info line).
    pub target_ev: f64,
    /// The resolved `normalize.auto_wb` (read-only info line).
    pub auto_wb: AutoWb,
    /// The panel sections this photo has values of its own in (`edited_sections`).
    pub edited: Vec<String>,
}

/// Paths a preset can never set (S01 §2.8); the panel shows the document's value.
pub const PHOTO_ONLY: [&str; 11] = [
    "normalize.subject_lift",
    "basic.wb_preset",
    "basic.wb_pick",
    "geometry.crop",
    "geometry.rotate",
    "geometry.flip_h",
    "geometry.flip_v",
    "geometry.straighten",
    "optics.distortion",
    "optics.distortion_amount",
    "retouch.spots",
];

/// The blend of a panel field path; None for photo-only, `curve.*`, `strength` and unknown paths.
pub fn blend_of(path: &str) -> Option<Blend> {
    match path {
        "basic.split_tone.shadow_hue"
        | "basic.split_tone.midtone_hue"
        | "basic.split_tone.highlight_hue" => Some(Blend::SplitHue),
        "basic.monochrome" => Some(Blend::Max),
        "detail.sharpen.radius"
        | "detail.sharpen.masking"
        | "detail.nr.detail"
        | "effects.grain.size" => Some(Blend::Replace),
        // Every other path `param_of` knows is a sum.
        _ => param_of(&Params::default(), path).map(|_| Blend::Add),
    }
}

/// `path`'s value in resolved `Params` (hsl by `HUES` index, split by `SPLIT_FIELDS` order, grain size 0 → 1.0 as the
/// render reads it); None for a path that is not a fine-tune field.
pub(crate) fn param_of(p: &Params, path: &str) -> Option<f64> {
    let v = match path {
        "basic.exposure_ev" => p.exposure_ev,
        "basic.temp" => p.temp,
        "basic.tint" => p.tint,
        "basic.contrast" => p.contrast,
        "basic.skew" => p.skew,
        "basic.highlights" => p.highlights,
        "basic.shadows" => p.shadows,
        "basic.whites" => p.whites,
        "basic.blacks" => p.blacks,
        "basic.saturation" => p.saturation,
        "basic.vibrance" => p.vibrance,
        "basic.monochrome" => p.mono,
        "detail.clarity" => p.clarity,
        "detail.dehaze" => p.dehaze,
        "detail.sharpen.amount" => p.sharpen_amount,
        "detail.sharpen.radius" => p.sharpen_radius,
        "detail.sharpen.masking" => p.sharpen_masking,
        "detail.nr.luma" => p.nr_luma,
        "detail.nr.color" => p.nr_color,
        "detail.nr.detail" => p.nr_detail,
        "effects.vignette" => p.vignette,
        "effects.fade" => p.fade,
        "effects.grain.amount" => p.grain_amount,
        "effects.grain.size" if p.grain_size > 0.0 => p.grain_size,
        "effects.grain.size" => 1.0,
        _ => return hsl_or_split(p, path),
    };
    Some(f64::from(v))
}

fn hsl_or_split(p: &Params, path: &str) -> Option<f64> {
    let v = if let Some(rest) = path.strip_prefix("basic.hsl.") {
        let (hue, ch) = rest.split_once('.')?;
        let i = HUES.iter().position(|h| *h == hue)?;
        let j = ["h", "s", "l"].iter().position(|c| *c == ch)?;
        *p.hsl.get(i)?.get(j)?
    } else {
        let key = path.strip_prefix("basic.split_tone.")?;
        let i = SPLIT_FIELDS.iter().position(|(k, _)| *k == key)?;
        *p.split.get(i)?
    };
    Some(f64::from(v))
}

/// Fine-tune values of `doc` over a preset given as ops, normalize and LUT strength (pure; the tests' entry, like
/// `resolve_ops`). `preset` and `preset_missing` describe the document's reference only: `fine_tune` sets them.
pub fn fine_tune_ops(
    preset_ops: &[Op],
    normalize: &Normalize,
    lut_strength: f32,
    doc: &EditDoc,
) -> FineTune {
    let alone = EditDoc {
        strength: doc.strength,
        ..Default::default()
    };
    let base_p = resolve_ops(preset_ops, normalize, lut_strength, &alone);
    let raw_p = resolve_unclamped(preset_ops, normalize, lut_strength, &alone);
    let shown_p = resolve_ops(preset_ops, normalize, lut_strength, doc);
    let own_of = |path: &str| {
        doc.get_value(path).and_then(|v| match v {
            Value::Bool(b) => Some(f64::from(u8::from(b))),
            v => v.as_f64(),
        })
    };
    // The render reads a saturation as f32: its photo hue counts when that is not 0.
    let has = |path: &str| own_of(path).is_some_and(|o| o as f32 != 0.0);
    let fields = panel()
        .sections
        .iter()
        .flat_map(|s| &s.controls)
        .flat_map(|c| &c.fields)
        .filter_map(|path| {
            let blend = blend_of(path)?;
            let base = param_of(&base_p, path)?;
            let own = own_of(path);
            let (mut offset, mut unset, mut live, mut seed) = (0.0, base, true, None);
            match blend {
                Blend::Add => {
                    offset = param_of(&raw_p, path)?;
                    let hue = path.replace("_sat", "_hue");
                    // Seed the hue only when the photo has none of its own, so a stored hue is never overwritten.
                    if path.ends_with("_sat") && !has(path) && own_of(&hue).is_none() {
                        let value = param_of(&shown_p, &hue)?;
                        seed = Some(Seed { path: hue, value });
                    }
                }
                Blend::Replace => {}
                Blend::SplitHue => {
                    live = has(&path.replace("_hue", "_sat"));
                    if live {
                        unset = 0.0;
                    }
                }
                Blend::Max => live = base <= 0.0,
            }
            let (own_lo, own_hi) = own_range(path);
            Some(FineField {
                path: path.clone(),
                blend,
                base,
                own,
                shown: param_of(&shown_p, path)?,
                unset,
                offset,
                own_lo,
                own_hi,
                live,
                seed,
            })
        })
        .collect();
    let ch = |c: &[[f32; 2]]| (!c.is_empty()).then(|| curve_samples(c, SAMPLES));
    let c = &base_p.curves_preset;
    FineTune {
        preset: doc.preset.clone(),
        preset_missing: false,
        strength: doc.strength.unwrap_or(1.0),
        fields,
        curve: PresetCurve {
            luma: ch(&c.luma),
            r: ch(&c.r),
            g: ch(&c.g),
            b: ch(&c.b),
        },
        lut: (lut_strength > 0.0).then(|| f64::from(shown_p.lut_strength)),
        target_ev: f64::from(shown_p.exposure_target_ev),
        auto_wb: shown_p.auto_wb.into(),
        edited: edited_sections(doc),
    }
}

/// Fine-tune values of `doc` over its own preset (`doc.preset` through `look_for`). A preset that is not installed is
/// not an error: the neutral preset stands in and `preset_missing` is true (S05-A33).
pub fn fine_tune(doc: &EditDoc) -> Result<FineTune, EditError> {
    doc.validate()?;
    let (look, preset_missing) = match look_for(doc) {
        Ok(look) => (look, false),
        Err(EditError::PresetMissing { .. }) => (neutral_look()?, true),
        Err(e) => return Err(e),
    };
    let lut = look.preset.lut.as_ref().map_or(0.0, |l| l.strength as f32);
    let mut out = fine_tune_ops(&look.preset.look.ops, &look.preset.normalize, lut, doc);
    out.preset_missing = preset_missing;
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ops(v: Value) -> Vec<Op> {
        serde_json::from_value(v).unwrap()
    }

    /// A document with the strength and own values given as (path, value).
    fn doc(strength: Option<f64>, own: &[(&str, Value)]) -> EditDoc {
        let mut d = EditDoc {
            strength,
            ..Default::default()
        };
        for (p, v) in own {
            d.set_value(p, v.clone()).unwrap();
        }
        d
    }

    fn fine(preset: Value, lut: f32, d: &EditDoc) -> FineTune {
        fine_tune_ops(&ops(preset), &Normalize::default(), lut, d)
    }

    fn field<'a>(f: &'a FineTune, path: &str) -> &'a FineField {
        f.fields.iter().find(|x| x.path == path).unwrap()
    }

    const SHUE: &str = "basic.split_tone.shadow_hue";
    const SSAT: &str = "basic.split_tone.shadow_sat";

    fn split_preset() -> Value {
        json!([{ "basic": { "split_tone": { "shadow_hue": 30, "shadow_sat": 40 } } }])
    }

    #[test]
    fn s10_a63_split_hue_follows_own_saturation_and_seeds() {
        let f = fine(split_preset(), 0.0, &doc(None, &[]));
        let (hue, sat) = (field(&f, SHUE), field(&f, SSAT));
        assert_eq!(
            (hue.blend, hue.shown, hue.live),
            (Blend::SplitHue, 30.0, false)
        );
        assert_eq!(
            sat.seed,
            Some(Seed {
                path: SHUE.to_string(),
                value: 30.0
            })
        );
        // Own saturation plus the seed: the hue stays 30 and no seed is left.
        let d = doc(None, &[(SSAT, json!(10)), (SHUE, json!(30))]);
        let f = fine(split_preset(), 0.0, &d);
        assert_eq!((field(&f, SHUE).shown, field(&f, SHUE).live), (30.0, true));
        assert_eq!(field(&f, SSAT).seed, None);
        // A stored own hue with saturation 0 is not overwritten by a seed.
        let d = doc(None, &[(SHUE, json!(200))]);
        assert_eq!(field(&fine(split_preset(), 0.0, &d), SSAT).seed, None);
        // Own hue 200 wins.
        let d = doc(None, &[(SSAT, json!(10)), (SHUE, json!(200))]);
        assert_eq!(field(&fine(split_preset(), 0.0, &d), SHUE).shown, 200.0);
        // A live hue with no own hue is 0 in the render, and `unset` says so.
        let f = fine(split_preset(), 0.0, &doc(None, &[(SSAT, json!(10))]));
        let hue = field(&f, SHUE);
        assert_eq!((hue.shown, hue.unset, hue.base), (0.0, 0.0, 30.0));
    }

    #[test]
    fn s10_a63_monochrome_fades_in_with_strength_and_is_locked() {
        let mono = json!([{ "basic": { "monochrome": true } }]);
        let f = fine(mono.clone(), 0.0, &doc(Some(0.5), &[]));
        let m = field(&f, "basic.monochrome");
        assert_eq!(
            (m.blend, m.base, m.shown, m.live),
            (Blend::Max, 0.5, 0.5, false)
        );
        let f = fine(
            mono,
            0.0,
            &doc(Some(0.5), &[("basic.monochrome", json!(true))]),
        );
        assert_eq!(field(&f, "basic.monochrome").shown, 1.0);
        let f = fine(json!([]), 0.0, &doc(None, &[]));
        assert!(field(&f, "basic.monochrome").live);
    }

    #[test]
    fn s10_a63_replace_fields_fall_back_and_are_not_scaled() {
        let f = fine(json!([]), 0.0, &doc(None, &[]));
        for (path, want) in [
            ("detail.sharpen.radius", 1.0),
            ("detail.sharpen.masking", 0.0),
            ("detail.nr.detail", 50.0),
            ("effects.grain.size", 1.0),
        ] {
            let x = field(&f, path);
            assert_eq!(
                (x.blend, x.base, x.shown, x.unset, x.offset),
                (Blend::Replace, want, want, want, 0.0),
                "{path}"
            );
        }
        let preset = json!([{ "detail": { "sharpen": { "radius": 2.0 } } }]);
        for s in [0.5, 1.5] {
            let f = fine(preset.clone(), 0.0, &doc(Some(s), &[]));
            assert_eq!(field(&f, "detail.sharpen.radius").base, 2.0);
        }
        let d = doc(None, &[("detail.sharpen.radius", json!(1.5))]);
        assert_eq!(
            field(&fine(preset, 0.0, &d), "detail.sharpen.radius").shown,
            1.5
        );
    }

    #[test]
    fn s10_a61_preset_curve_and_lut() {
        let preset = json!([{ "curve": { "luma": [[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]] } }]);
        let half = fine(preset.clone(), 0.8, &doc(Some(0.5), &[]));
        let by_hand = [[0.0, 0.0], [0.5, 0.65], [1.0, 1.0]];
        assert_eq!(half.curve.luma, Some(curve_samples(&by_hand, SAMPLES)));
        assert_eq!(
            (&half.curve.r, &half.curve.g, &half.curve.b),
            (&None, &None, &None)
        );
        assert_eq!(half.lut.map(|l| (l * 1e4).round() / 1e4), Some(0.4));
        let zero = fine(preset, 0.0, &doc(Some(0.0), &[]));
        let line = zero.curve.luma.unwrap();
        assert_eq!(line.len(), SAMPLES);
        for (i, v) in line.iter().enumerate() {
            assert!(
                (v - i as f32 / (SAMPLES - 1) as f32).abs() < 1e-3,
                "{i}: {v}"
            );
        }
        assert_eq!(zero.lut, None);
    }

    #[test]
    fn s10_a61_info_lines_read_the_resolved_normalize() {
        let n = Normalize {
            exposure_target_ev: 0.4,
            auto_wb: AutoWb::Full,
        };
        let f = fine_tune_ops(&[], &n, 0.0, &doc(Some(0.5), &[]));
        assert_eq!((f.target_ev as f32, f.auto_wb), (0.2, AutoWb::Full));
    }

    #[test]
    fn s10_a61_missing_preset_is_not_an_error() {
        let mut d = doc(None, &[("basic.contrast", json!(12))]);
        d.preset = Some("nope@1".to_string());
        let f = fine_tune(&d).unwrap();
        assert!(f.preset_missing);
        assert_eq!(f.preset.as_deref(), Some("nope@1"));
        let c = field(&f, "basic.contrast");
        assert_eq!((c.base, c.own, c.shown), (0.0, Some(12.0), 12.0));
        assert_eq!(field(&f, "detail.sharpen.radius").base, 1.0);
        assert_eq!((f.lut, f.curve.luma), (None, None));
        let none = fine_tune(&doc(None, &[])).unwrap();
        assert_eq!((none.preset, none.preset_missing), (None, false));
    }

    #[test]
    fn s10_a63_own_below_zero_lowers_a_0_100_add_field() {
        let preset = json!([{ "effects": { "fade": 90 } }]);
        // 90 × 1.5 = 135 is not clamped at the top (as in v1); own −20 lowers it to 115.
        let d = doc(Some(1.5), &[("effects.fade", json!(-20))]);
        let f = field(&fine(preset.clone(), 0.0, &d), "effects.fade").clone();
        assert_eq!(
            (f.base, f.unset, f.offset, f.shown, f.own_lo, f.own_hi),
            (135.0, 135.0, 135.0, 115.0, -100.0, 100.0)
        );
        let d = doc(None, &[("effects.fade", json!(-30))]);
        let f = field(&fine(preset, 0.0, &d), "effects.fade").clone();
        assert_eq!((f.base, f.own, f.shown), (90.0, Some(-30.0), 60.0));
        let f = fine(json!([]), 0.0, &d);
        assert_eq!(field(&f, "effects.fade").shown, 0.0);
    }
}
