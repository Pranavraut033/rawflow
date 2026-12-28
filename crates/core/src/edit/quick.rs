// SPDX-License-Identifier: GPL-3.0-or-later
//! Quick edit in Library (S15 §2 L3) and "Which do you prefer?" (S15 §4): small moves of the shown values, made from
//! the values the panel shows, so a look's own part is never overwritten.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{fine_tune, EditDoc, EditError, FineTune};
use crate::auto::own_target;
use serde::{Deserialize, Serialize};
use serde_json::json;

const EXPOSURE: &str = "basic.exposure_ev";
const TEMP: &str = "basic.temp";
const CONTRAST: &str = "basic.contrast";
const VIBRANCE: &str = "basic.vibrance";
const FADE: &str = "effects.fade";
const STRAIGHTEN: &str = "geometry.straighten";

/// One change of the quick sliders; an absent field stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct QuickEdit {
    /// True: each number is added to what the photo shows. False: it is the value to show, as on the panel's slider.
    pub add: bool,
    #[serde(default)]
    pub exposure_ev: Option<f64>,
    /// Warmth, the panel's Temperature.
    #[serde(default)]
    pub temp: Option<f64>,
    #[serde(default)]
    pub contrast: Option<f64>,
    /// Degrees; never added (`add` must be false).
    #[serde(default)]
    pub straighten: Option<f64>,
}

impl QuickEdit {
    pub(crate) fn check(&self) -> Result<(), EditError> {
        let arg = |name: &str, why: &str| {
            Err(EditError::Arg {
                name: name.to_string(),
                why: why.to_string(),
            })
        };
        for (name, v) in [
            ("exposure_ev", self.exposure_ev),
            ("temp", self.temp),
            ("contrast", self.contrast),
            ("straighten", self.straighten),
        ] {
            if v.is_some_and(|v| !v.is_finite()) {
                return arg(name, "must be a number");
            }
        }
        if self.add && self.straighten.is_some() {
            return arg("straighten", "an angle belongs to one photo; set it");
        }
        Ok(())
    }
}

/// Puts the panel slider of `path` at `position` (kept in its range, on its step).
fn put_shown(doc: &mut EditDoc, ft: &FineTune, path: &str, position: f64) -> Result<(), EditError> {
    let step = if path == EXPOSURE { 0.05 } else { 1.0 };
    doc.set_value(path, json!(own_target(ft, path, position, step)))
}

/// Moves the slider of `path` by `delta` from where it stands; 0 leaves the stored value as it is.
fn nudge(doc: &mut EditDoc, ft: &FineTune, path: &str, delta: f64) -> Result<(), EditError> {
    if delta == 0.0 {
        return Ok(());
    }
    let shown = ft.fields.iter().find(|f| f.path == path);
    put_shown(doc, ft, path, shown.map_or(0.0, |f| f.shown) + delta)
}

/// `doc` with the quick sliders moved.
pub fn quick_edit(doc: &EditDoc, q: &QuickEdit) -> Result<EditDoc, EditError> {
    q.check()?;
    let ft = fine_tune(doc)?;
    let mut out = doc.clone();
    for (path, v) in [
        (EXPOSURE, q.exposure_ev),
        (TEMP, q.temp),
        (CONTRAST, q.contrast),
    ] {
        match v {
            Some(v) if q.add => nudge(&mut out, &ft, path, v)?,
            Some(v) => put_shown(&mut out, &ft, path, v)?,
            None => {}
        }
    }
    if let Some(v) = q.straighten {
        let (lo, hi) = super::range(STRAIGHTEN);
        let v = (v.max(lo).min(hi) * 10.0).round() / 10.0;
        out.set_value(STRAIGHTEN, json!(v))?;
    }
    Ok(out.canonical())
}

// ---------- which do you prefer? ----------

/// The questions in order: the field, how far each side moves it, and what each side is called. Proposed values [P].
const PAIRS: [(&str, f64, f64, &str, &str); 5] = [
    (TEMP, -12.0, 12.0, "Cooler", "Warmer"),
    (
        CONTRAST,
        -15.0,
        15.0,
        "Softer contrast",
        "Stronger contrast",
    ),
    (EXPOSURE, -0.3, 0.3, "Darker", "Brighter"),
    (VIBRANCE, -20.0, 20.0, "Calmer colours", "Stronger colours"),
    (FADE, 0.0, 20.0, "Deep blacks", "Faded blacks"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PreferSide {
    pub label: String,
    pub doc: EditDoc,
}

/// Two versions of one photo that differ in one plain way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PreferPair {
    /// This question's place, from 0; ask for `step + 1` next.
    pub step: u32,
    pub total: u32,
    pub a: PreferSide,
    pub b: PreferSide,
}

/// Question `step` of "Which do you prefer?" about `doc`, the document chosen last (or the photo's own at the start).
/// A question that would show no difference is passed over: a slider at its end, colour on a black and white photo.
/// None after the last one. Writes nothing.
pub fn prefer_pair(doc: &EditDoc, step: u32) -> Result<Option<PreferPair>, EditError> {
    let ft = fine_tune(doc)?;
    let mono = ft
        .fields
        .iter()
        .any(|f| f.path == "basic.monochrome" && f.shown > 0.0);
    for (i, (path, da, db, la, lb)) in (0u32..).zip(PAIRS).skip(step as usize) {
        if mono && matches!(path, TEMP | VIBRANCE) {
            continue;
        }
        let side = |delta: f64, label: &str| {
            let mut d = doc.clone();
            nudge(&mut d, &ft, path, delta)?;
            Ok::<_, EditError>(PreferSide {
                label: label.to_string(),
                doc: d.canonical(),
            })
        };
        let (a, b) = (side(da, la)?, side(db, lb)?);
        if a.doc != b.doc {
            return Ok(Some(PreferPair {
                step: i,
                total: PAIRS.len() as u32,
                a,
                b,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn s15_quick_edit_adds_to_and_sets_what_is_shown() {
        let mut doc = crate::edit::implicit();
        doc.set("exposure_ev", "0.5").unwrap();
        let base = fine_tune(&doc).unwrap();
        let shown = |d: &EditDoc, p: &str| {
            let f = fine_tune(d).unwrap();
            f.fields.iter().find(|x| x.path == p).unwrap().shown
        };
        let q = QuickEdit {
            add: true,
            exposure_ev: Some(0.25),
            temp: Some(500.0),
            ..Default::default()
        };
        let out = quick_edit(&doc, &q).unwrap();
        assert!((shown(&out, EXPOSURE) - 0.75).abs() < 1e-5);
        assert_eq!(shown(&out, TEMP), 100.0, "kept in the slider's range");
        assert_eq!(shown(&out, CONTRAST), {
            let f = base.fields.iter().find(|x| x.path == CONTRAST);
            f.unwrap().shown
        });
        let q = QuickEdit {
            exposure_ev: Some(-1.0),
            straighten: Some(1.24),
            ..Default::default()
        };
        let out = quick_edit(&doc, &q).unwrap();
        assert!((shown(&out, EXPOSURE) + 1.0).abs() < 1e-5);
        assert_eq!(out.get_value(STRAIGHTEN), Some(json!(1.2)));
        let q = QuickEdit {
            add: true,
            straighten: Some(1.0),
            ..Default::default()
        };
        assert_eq!(quick_edit(&doc, &q).unwrap_err().code(), "E_ARG");
    }

    #[test]
    fn s15_prefer_pairs_build_on_the_choice_and_end() {
        let mut doc = crate::edit::implicit();
        let (mut step, mut asked) = (0, 0);
        while let Some(p) = prefer_pair(&doc, step).unwrap() {
            assert_ne!(p.a.doc, p.b.doc);
            (doc, step, asked) = (p.b.doc, p.step + 1, asked + 1);
        }
        assert_eq!(asked, 5);
        for (path, _, db, ..) in PAIRS {
            assert_eq!(doc.get_value(path).unwrap().as_f64(), Some(db), "{path}");
        }
        doc.set("monochrome", "true").unwrap();
        assert_eq!(prefer_pair(&doc, 0).unwrap().unwrap().step, 1);
    }
}
