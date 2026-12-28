// SPDX-License-Identifier: GPL-3.0-or-later
//! What changed between two edits, in the words and numbers of the panel (S15 §3.7). The photo's own values decide
//! *whether* a control changed; the value shown is the one its slider shows, so with a preset it is the total.
use super::fine::{blend_of, param_of};
use super::{
    neutral_look, panel, resolve, ControlKind, EditDoc, LocalMask, Op, Panel, PanelControl,
};
use crate::look::Params;
use crate::presets;
use crate::render::Look;
use serde_json::{Map, Value};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Fields a document can hold that no control of the panel owns: path, name, section.
const NO_CONTROL: [(&str, &str, &str); 5] = [
    ("geometry.vertical", "Vertical", "geometry"),
    ("geometry.horizontal", "Horizontal", "geometry"),
    ("detail.clarity_edge_aware", "Clarity edges", "detail"),
    ("normalize.exposure_target_ev", "Exposure target", "light"),
    ("normalize.auto_wb", "Automatic white balance", "wb"),
];

/// One changed control. `old` and `new` are absent where a control has no value to print (a curve, a crop).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Change {
    /// The control's id: two steps with the same one changed the same control.
    pub id: String,
    /// A `Panel` section id, or `look`, `masks`, `retouch`.
    pub section: &'static str,
    pub label: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// One document, read once for the comparison with the step before it and the step after it.
pub(crate) struct Side {
    /// Canonical, without `retouch` and `local`: neither has a slider value, and they can be large.
    doc: EditDoc,
    own: Map<String, Value>,
    spots: Vec<super::Spot>,
    masks: Vec<LocalMask>,
    params: OnceCell<Params>,
}

impl Side {
    pub fn new(doc: &EditDoc) -> Side {
        let mut doc = doc.canonical();
        let (spots, masks) = (doc.spots().to_vec(), doc.masks().to_vec());
        doc.ops
            .retain(|o| !matches!(o, Op::Retouch(_) | Op::Local(_)));
        let mut own = Map::new();
        for op in &doc.ops {
            if let Ok(Value::Object(o)) = serde_json::to_value(op) {
                own.extend(o);
            }
        }
        for (key, v) in [
            ("strength", serde_json::to_value(doc.strength)),
            ("normalize", serde_json::to_value(&doc.normalize)),
        ] {
            if let Ok(v) = v {
                own.insert(key.to_string(), v);
            }
        }
        Side {
            doc,
            own,
            spots,
            masks,
            params: OnceCell::new(),
        }
    }

    fn own(&self, path: &str) -> Option<&Value> {
        let mut parts = path.split('.');
        let head = self.own.get(parts.next()?)?;
        parts
            .try_fold(head, |v, p| v.get(p))
            .filter(|v| !v.is_null())
    }
}

/// The panel and the installed looks, read once for a whole list of steps.
pub(crate) struct Describer {
    panel: Panel,
    looks: Arc<BTreeMap<String, Look>>,
    neutral: Option<Look>,
}

impl Describer {
    pub fn new() -> Describer {
        Describer {
            panel: panel(),
            looks: presets::cached(),
            neutral: neutral_look().ok(),
        }
    }

    /// The name of a preset reference; its id when it is not installed.
    fn look_name(&self, r: &str) -> String {
        let id = r.split('@').next().unwrap_or(r);
        self.looks
            .get(id)
            .map_or_else(|| id.to_string(), |l| l.preset.name.clone())
    }

    /// "Muted Slide 70%"; the strength is left out at 100 %.
    pub fn look_title(&self, doc: &EditDoc) -> Option<String> {
        let name = self.look_name(doc.preset.as_deref()?);
        let pct = (doc.strength.unwrap_or(1.0) * 100.0).round();
        Some(if pct == 100.0 {
            name
        } else {
            format!("{name} {pct:.0}%")
        })
    }

    fn params<'a>(&self, s: &'a Side) -> &'a Params {
        s.params.get_or_init(|| {
            let id = s.doc.preset.as_deref().and_then(|r| r.split('@').next());
            // As `fine_tune`: the neutral preset stands in for one that is not installed.
            id.and_then(|id| self.looks.get(id))
                .or(self.neutral.as_ref())
                .map_or_else(Params::default, |l| resolve(&l.preset, &s.doc))
        })
    }

    fn number(&self, s: &Side, path: &str) -> Option<f64> {
        if blend_of(path).is_some() {
            return param_of(self.params(s), path);
        }
        s.own(path).and_then(Value::as_f64)
    }

    fn value(&self, s: &Side, c: &PanelControl) -> Option<String> {
        Some(match &c.kind {
            ControlKind::Slider { default, .. } if c.id == "strength" => {
                let v = self.number(s, &c.id).or(*default)?;
                format!("{:.0} %", v * 100.0)
            }
            ControlKind::Slider {
                lo,
                hi,
                step,
                default,
            } => {
                let v = self.number(s, &c.id).or(*default).unwrap_or(0.0);
                slider_text(v.max(*lo).min(*hi), *step, *lo < 0.0)
            }
            ControlKind::Switch { default } => {
                let own = s.own(&c.id).and_then(Value::as_bool);
                let on = match blend_of(&c.id) {
                    Some(_) => self.number(s, &c.id).is_some_and(|v| v > 0.0),
                    None => own.unwrap_or(*default),
                };
                on_off(on)
            }
            ControlKind::Choice { default, options } => {
                let v = s.own(&c.id).and_then(Value::as_str).unwrap_or(default);
                options.iter().find(|o| o.value == v)?.label.clone()
            }
            ControlKind::Rotate => format!("{:.0}°", self.number(s, &c.id).unwrap_or(0.0)),
            _ => return None,
        })
    }

    /// Every control that differs, in panel order, with the look first and the masks last.
    pub fn changes(&self, a: &Side, b: &Side) -> Vec<Change> {
        let mut out = Vec::new();
        if a.doc.preset != b.doc.preset {
            let name = |s: &Side| {
                let r = s.doc.preset.as_deref();
                Some(r.map_or_else(|| "None".to_string(), |r| self.look_name(r)))
            };
            out.push(Change {
                id: "preset".to_string(),
                section: "look",
                label: "Look".to_string(),
                old: name(a),
                new: name(b),
            });
        }
        self.control(a, b, "look", &self.panel.strength, &mut out);
        for s in &self.panel.sections {
            let section = section_id(&s.id);
            for c in &s.controls {
                match &c.kind {
                    ControlKind::Hsl { tabs } => tabs
                        .iter()
                        .flat_map(|t| &t.controls)
                        .for_each(|c| self.control(a, b, section, c, &mut out)),
                    ControlKind::SplitTone { controls } => controls
                        .iter()
                        .for_each(|c| self.control(a, b, section, c, &mut out)),
                    ControlKind::Retouch => retouch(a, b, c, &mut out),
                    _ => self.control(a, b, section, c, &mut out),
                }
            }
        }
        // A strength set for the first time writes its hue too, and the picker replaces the preset: one act each.
        let has = |id: &str| out.iter().any(|c| c.id == id);
        let (picked, sats) = (
            has("wb_picker"),
            ["shadow", "midtone", "highlight"]
                .map(|z| (z, has(&format!("basic.split_tone.{z}_sat")))),
        );
        out.retain(|c| {
            let seeded = sats.iter().any(|(z, sat)| {
                *sat && c.id == format!("basic.split_tone.{z}_hue")
                    && (a.own(&c.id).is_none() || b.own(&c.id).is_none())
            });
            let replaced = picked && c.id == "basic.wb_preset";
            !seeded && !replaced
        });
        for (path, label, section) in NO_CONTROL {
            let owned = |c: &PanelControl| c.fields.iter().any(|f| f == path);
            if a.own(path) == b.own(path)
                || self
                    .panel
                    .sections
                    .iter()
                    .any(|s| s.controls.iter().any(owned))
            {
                continue;
            }
            let text = |s: &Side| {
                let step = match section {
                    "geometry" => 1.0,
                    "light" => 0.1,
                    _ => return None,
                };
                let v = s.own(path).and_then(Value::as_f64).unwrap_or(0.0);
                Some(slider_text(v, step, true))
            };
            out.push(Change {
                id: path.to_string(),
                section,
                label: label.to_string(),
                old: text(a),
                new: text(b),
            });
        }
        self.masks(a, b, &mut out);
        out
    }

    fn control(
        &self,
        a: &Side,
        b: &Side,
        section: &'static str,
        c: &PanelControl,
        out: &mut Vec<Change>,
    ) {
        if c.fields.iter().any(|f| a.own(f) != b.own(f)) {
            out.push(Change {
                id: c.id.clone(),
                section,
                label: c.label.clone(),
                old: self.value(a, c),
                new: self.value(b, c),
            });
        }
    }

    fn masks(&self, a: &Side, b: &Side, out: &mut Vec<Change>) {
        let mut push = |id: String, label: String, values: Option<(String, String)>| {
            let (old, new) = values.unzip();
            out.push(Change {
                id,
                section: "masks",
                label,
                old,
                new,
            });
        };
        if a.masks.len() != b.masks.len() {
            let n = (a.masks.len().to_string(), b.masks.len().to_string());
            return push("masks".to_string(), "Masks".to_string(), Some(n));
        }
        for (i, (x, y)) in a.masks.iter().zip(&b.masks).enumerate() {
            if x == y {
                continue;
            }
            let name = format!("Mask {}", i + 1);
            let id = |field: &str| format!("masks.{i}.{field}");
            let (Ok(ax), Ok(ay)) = (
                serde_json::to_value(&x.adjust),
                serde_json::to_value(&y.adjust),
            ) else {
                continue;
            };
            let mut slid = false;
            for c in self.panel.sections.iter().flat_map(|s| &s.controls) {
                let (Some(field), ControlKind::Slider { step, .. }) =
                    (c.id.strip_prefix("basic."), &c.kind)
                else {
                    continue;
                };
                let num = |v: &Value| v.get(field).and_then(Value::as_f64).unwrap_or(0.0);
                let (from, to) = (num(&ax), num(&ay));
                if from != to {
                    let text = |v| slider_text(v, *step, true);
                    let label = format!("{name} {}", c.label.to_lowercase());
                    push(id(field), label, Some((text(from), text(to))));
                    slid = true;
                }
            }
            if x.amount != y.amount {
                let text = |v: f64| format!("{:.0} %", v * 100.0);
                let values = (text(x.amount), text(y.amount));
                push(id("amount"), format!("{name} strength"), Some(values));
            } else if x.off != y.off {
                push(id("off"), name, Some((on_off(!x.off), on_off(!y.off))));
            } else if !slid {
                push(id("shape"), name, None);
            }
        }
    }
}

fn retouch(a: &Side, b: &Side, c: &PanelControl, out: &mut Vec<Change>) {
    if a.spots != b.spots {
        // Moving a spot changes no count.
        let n = (a.spots.len() != b.spots.len())
            .then(|| (a.spots.len().to_string(), b.spots.len().to_string()));
        let (old, new) = n.unzip();
        out.push(Change {
            id: c.id.clone(),
            section: "retouch",
            label: c.label.clone(),
            old,
            new,
        });
    }
}

fn section_id(id: &str) -> &'static str {
    [
        "light", "wb", "colour", "detail", "effects", "geometry", "optics",
    ]
    .into_iter()
    .find(|s| *s == id)
    .unwrap_or("several")
}

fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_string()
}

/// The first two names, then "2 more"; None for no change.
pub(crate) fn names(c: &[Change]) -> Option<String> {
    let two: Vec<&str> = c.iter().take(2).map(|c| c.label.as_str()).collect();
    let more = c.len().saturating_sub(2);
    match (two.is_empty(), more) {
        (true, _) => None,
        (_, 0) => Some(two.join(", ")),
        _ => Some(format!("{}, {more} more", two.join(", "))),
    }
}

/// The digits a slider shows (`SliderText.format` in the Mac app): the decimals of `step`, and one more for a value they
/// cannot write. A slider that goes both ways gets its sign, "+25" or "−25".
fn slider_text(v: f64, step: f64, signed: bool) -> String {
    let writes = |v: f64, d: usize| {
        let scaled = v * 10f64.powi(i32::try_from(d).unwrap_or(0));
        (scaled - scaled.round()).abs() < 1e-4
    };
    let base = (0..3).find(|d| writes(step, *d)).unwrap_or(3);
    let decimals = if writes(v, base) { base } else { base + 1 };
    let digits = format!("{:.*}", decimals, v.abs());
    let zero = digits.bytes().all(|b| matches!(b, b'0' | b'.'));
    let sign = match (zero, v < 0.0, signed) {
        (true, ..) | (_, false, false) => "",
        (_, true, _) => "−",
        _ => "+",
    };
    format!("{sign}{digits}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn side(kv: &[(&str, &str)]) -> Side {
        let mut d = super::super::implicit();
        for (k, v) in kv {
            d.set(k, v).unwrap();
        }
        Side::new(&d)
    }

    fn one(d: &Describer, a: &Side, b: &Side) -> (String, String) {
        let c = d.changes(a, b);
        assert_eq!(c.len(), 1, "{c:?}");
        (c[0].old.clone().unwrap(), c[0].new.clone().unwrap())
    }

    #[test]
    fn s15_h1_values_are_the_ones_the_slider_shows() {
        assert_eq!(slider_text(25.0, 1.0, true), "+25");
        assert_eq!(slider_text(-0.03, 0.05, true), "−0.03");
        assert_eq!(slider_text(12.3, 1.0, true), "+12.3");
        assert_eq!(slider_text(-0.0, 0.05, true), "0.00");
        assert_eq!(slider_text(40.0, 1.0, false), "40");

        // With and without a preset, the number is `fine_tune`'s `shown`.
        let d = Describer::new();
        let (id, _) = d
            .looks
            .iter()
            .find(|(_, l)| {
                let p = resolve(&l.preset, &EditDoc::default());
                p.blacks != 0.0 && p.blacks.abs() < 60.0
            })
            .unwrap();
        for preset in [id.as_str(), "true-natural"] {
            let r = format!("{preset}@1.0.0");
            let at = |v: &str| {
                let mut doc = EditDoc::default();
                doc.set("preset", &r).unwrap();
                doc.set("basic.blacks", v).unwrap();
                let shown = super::super::fine_tune(&doc)
                    .unwrap()
                    .fields
                    .into_iter()
                    .find(|f| f.path == "basic.blacks")
                    .unwrap()
                    .shown;
                (Side::new(&doc), slider_text(shown, 1.0, true))
            };
            let ((a, old), (b, new)) = (at("35"), at("25"));
            assert_eq!(one(&d, &a, &b), (old, new), "{preset}");
        }
    }

    #[test]
    fn s15_h2_names_two_controls_and_counts_the_rest() {
        let d = Describer::new();
        let a = side(&[]);
        let b = side(&[
            ("basic.exposure_ev", "0.5"),
            ("basic.contrast", "10"),
            ("effects.vignette", "-20"),
            ("basic.hsl.red.s", "5"),
        ]);
        let c = d.changes(&a, &b);
        assert_eq!(names(&c).unwrap(), "Exposure, Contrast, 2 more");
        assert_eq!(names(&[]), None);
        // The seeded hue belongs to its strength.
        let b = side(&[
            ("basic.split_tone.shadow_hue", "200"),
            ("basic.split_tone.shadow_sat", "10"),
        ]);
        assert_eq!(names(&d.changes(&a, &b)).unwrap(), "Shadow strength");
        // A field without a control still has a name.
        let b = side(&[("geometry.vertical", "12")]);
        assert_eq!(one(&d, &a, &b), ("0".into(), "+12".into()));
        // A change of look alone does not list the sliders it moves.
        let b = side(&[("preset", "muted-slide@1.0.0"), ("strength", "0.7")]);
        assert_eq!(names(&d.changes(&a, &b)).unwrap(), "Look, Strength");
    }
}
