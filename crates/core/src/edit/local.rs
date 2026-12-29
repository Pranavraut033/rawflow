// SPDX-License-Identifier: GPL-3.0-or-later
//! The `local` op (S01 §3.2.1): up to eight masks, each a stack of shapes with its own sliders. Types, limits and
//! validation only; `crate::local` draws them.
//!
//! Positions are fractions of the decoded frame, as in `Spot`, so a crop or a turn never moves a mask. Radii are
//! fractions of its **width**. A mask that cannot be computed (no model, or another one than the edit names) is
//! skipped whole: taking it as empty and then inverting it would change the entire photo.

use super::{invalid, round4, EditError};
use serde::{Deserialize, Serialize};

/// Most masks of one photo.
pub const MAX_MASKS: usize = 8;
/// Most parts of one mask.
pub const MAX_PARTS: usize = 6;
/// Most brush strokes and lasso loops in one document, over all masks. The outlines measured for S01 §3.2.1 took 10 to 126 points per
/// stroke, so both limits leave room for 20 points in each of 400 strokes.
pub const MAX_STROKES: usize = 400;
/// Most points of strokes and loops in one document, over all masks.
pub const MAX_STROKE_POINTS: usize = 8000;
/// The largest coordinate of a stroke or loop: 0..=4095 spans the frame on both axes.
pub const STROKE_GRID: u16 = 4095;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn one() -> f64 {
    1.0
}
/// On the 1e-4 grid, and never −0.
fn grid(v: &mut f64) {
    *v = round4(*v) + 0.0;
}

/// The masks of a photo, in the order the list shows. Their effects add up, so the order changes no pixel.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Local {
    pub masks: Vec<LocalMask>,
}

/// One mask: `parts` in order, what they add × `range` (a brush or lasso on another shape is not), then `invert`, then
/// × `amount`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalMask {
    /// 1 to 6; the first one adds.
    pub parts: Vec<MaskPart>,
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub invert: bool,
    /// Kept in the list but without effect.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub off: bool,
    /// 0..=1; absent = 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<f64>"))]
    pub amount: f64,
    #[serde(default, skip_serializing_if = "MaskRange::is_all")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<MaskRange>"))]
    pub range: MaskRange,
    #[serde(default, skip_serializing_if = "LocalAdjust::is_neutral")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<LocalAdjust>"))]
    pub adjust: LocalAdjust,
}

/// How a part joins the ones before it: `add` is the larger weight, `subtract` takes its weight away.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PartOp {
    #[default]
    Add,
    Subtract,
}

impl PartOp {
    fn is_add(&self) -> bool {
        *self == Self::Add
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MaskPart {
    /// Absent = `add`.
    #[serde(default, skip_serializing_if = "PartOp::is_add")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<PartOp>"))]
    pub op: PartOp,
    /// Turns this shape inside out before it joins.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub invert: bool,
    pub shape: MaskShape,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MaskShape {
    /// Full at (x0, y0), nothing at (x1, y1), each −1..=2.
    Linear { x0: f64, y0: f64, x1: f64, y1: f64 },
    /// An ellipse round (x, y), −1..=2: radii 0.001..=2 of the width, `angle` −180..=180 degrees clockwise,
    /// `feather` 0..=1 the share of the radius that is soft edge.
    Radial {
        x: f64,
        y: f64,
        rx: f64,
        ry: f64,
        angle: f64,
        feather: f64,
    },
    /// Strokes in order; each paints or erases.
    Brush { strokes: Vec<MaskStroke> },
    /// What lies inside lines drawn by hand; loops in order, each adds or cuts out.
    Lasso { loops: Vec<MaskLoop> },
    /// The people in the photo, as found by the model with this id.
    Subject { model: String },
    /// The sky, as found by the model with this id.
    Sky { model: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MaskStroke {
    /// Brush radius as a fraction of the decoded width, 0.001..=0.25.
    pub r: f64,
    /// The share of the radius that is soft edge, 0..=1.
    pub soft: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub erase: bool,
    /// x, y, x, y …: each 0..=4095, from one edge of the decoded frame to the other.
    pub pts: Vec<u16>,
}

/// A closed line as it was drawn: the last point joins the first. Where it crosses itself, both sides are inside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MaskLoop {
    /// Cuts the inside out of the loops before it.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub cut: bool,
    /// x, y, x, y … as in `MaskStroke`, at least three places.
    pub pts: Vec<u16>,
}

/// Keeps a mask to some of the pixels it covers. With both, a pixel must be in both.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MaskRange {
    /// Brightness, four rising stops 0..=1: nothing up to the first, full from the second to the third, nothing from
    /// the fourth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub luma: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub colour: Option<HueRange>,
}

impl MaskRange {
    fn is_all(&self) -> bool {
        *self == Self::default()
    }
}

/// Colours round `hue` (0..=360): full up to `width` degrees to each side, then fading out over `soft` more
/// (both 0..=180).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HueRange {
    pub hue: f64,
    pub width: f64,
    pub soft: f64,
}

macro_rules! adjust {
    ($($f:ident),*) => {
        /// What a mask does, on top of the photo's own values: `exposure_ev` −3..=3, the rest −100..=100. Absent = 0.
        #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS))]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[serde(deny_unknown_fields)]
        pub struct LocalAdjust {
            $(
                #[serde(default, skip_serializing_if = "is_zero")]
                #[cfg_attr(feature = "ts", ts(optional, as = "Option<f64>"))]
                pub $f: f64,
            )*
        }

        impl LocalAdjust {
            pub(super) fn each(&mut self) -> Vec<(&'static str, &mut f64)> {
                vec![$((stringify!($f), &mut self.$f)),*]
            }
        }
    };
}

adjust!(
    exposure_ev,
    contrast,
    highlights,
    shadows,
    whites,
    blacks,
    temp,
    tint,
    saturation
);

impl LocalMask {
    /// Whether it can change a pixel: not switched off, not at strength 0, and a slider is moved.
    pub fn is_active(&self) -> bool {
        !self.off && self.amount > 0.0 && !self.adjust.is_neutral()
    }
}

impl LocalAdjust {
    fn is_neutral(&self) -> bool {
        *self == Self::default()
    }
}

/// Every number of a shape with its name and allowed range; strokes and loops are `check`'s.
pub(super) fn shape_nums(s: &mut MaskShape) -> Vec<(&'static str, &mut f64, f64, f64)> {
    match s {
        MaskShape::Linear { x0, y0, x1, y1 } => vec![
            ("linear.x0", x0, -1.0, 2.0),
            ("linear.y0", y0, -1.0, 2.0),
            ("linear.x1", x1, -1.0, 2.0),
            ("linear.y1", y1, -1.0, 2.0),
        ],
        MaskShape::Radial {
            x,
            y,
            rx,
            ry,
            angle,
            feather,
        } => vec![
            ("radial.x", x, -1.0, 2.0),
            ("radial.y", y, -1.0, 2.0),
            ("radial.rx", rx, 0.001, 2.0),
            ("radial.ry", ry, 0.001, 2.0),
            ("radial.angle", angle, -180.0, 180.0),
            ("radial.feather", feather, 0.0, 1.0),
        ],
        MaskShape::Brush { .. }
        | MaskShape::Lasso { .. }
        | MaskShape::Subject { .. }
        | MaskShape::Sky { .. } => Vec::new(),
    }
}

impl MaskShape {
    /// Sets one number of a gradient or an ellipse by its field name; `E_ARG` for any other name.
    pub fn set(&mut self, field: &str, value: f64) -> Result<(), EditError> {
        let mut all = shape_nums(self);
        let own = |name: &'static str| name.split_once('.').map_or(name, |n| n.1);
        if let Some((_, v, ..)) = all.iter_mut().find(|n| own(n.0) == field) {
            **v = value;
            return Ok(());
        }
        let names: Vec<_> = all.iter().map(|n| own(n.0)).collect();
        Err(EditError::Arg {
            name: field.to_string(),
            why: if names.is_empty() {
                "this shape has no numbers to set".to_string()
            } else {
                format!("this shape has {}", names.join(", "))
            },
        })
    }
}

impl Local {
    /// Every number on the 1e-4 grid, which bounds the size of a full document (S01 §3.1).
    pub(super) fn rounded(&self) -> Local {
        let mut out = self.clone();
        for m in &mut out.masks {
            grid(&mut m.amount);
            m.range.luma.iter_mut().flatten().for_each(grid);
            if let Some(c) = &mut m.range.colour {
                grid(&mut c.hue);
                grid(&mut c.width);
                grid(&mut c.soft);
            }
            m.adjust.each().into_iter().for_each(|(_, v)| grid(v));
            for p in &mut m.parts {
                shape_nums(&mut p.shape)
                    .into_iter()
                    .for_each(|(_, v, ..)| grid(v));
                if let MaskShape::Brush { strokes } = &mut p.shape {
                    for s in strokes {
                        grid(&mut s.r);
                        grid(&mut s.soft);
                    }
                }
            }
        }
        out
    }

    /// Every rule of S01 §3.2.1, on the values as they are stored (`rounded`).
    pub(super) fn check(&self) -> Result<(), EditError> {
        if self.masks.len() > MAX_MASKS {
            return Err(invalid("local.masks", "at most 8 masks"));
        }
        let (mut strokes, mut points) = (0, 0);
        for (i, m) in self.rounded().masks.iter_mut().enumerate() {
            let at = |field: &str| format!("local.masks[{i}].{field}");
            // A NaN is in no range.
            let within = |field: &str, v: f64, lo: f64, hi: f64| {
                if (lo..=hi).contains(&v) {
                    Ok(())
                } else {
                    Err(invalid(
                        &at(field),
                        &format!("must be between {lo} and {hi}"),
                    ))
                }
            };
            within("amount", m.amount, 0.0, 1.0)?;
            for (name, v) in m.adjust.each() {
                let hi = if name == "exposure_ev" { 3.0 } else { 100.0 };
                within(&format!("adjust.{name}"), *v, -hi, hi)?;
            }
            if let Some(stops) = m.range.luma {
                for v in stops {
                    within("range.luma", v, 0.0, 1.0)?;
                }
                if !stops.is_sorted() {
                    return Err(invalid(&at("range.luma"), "the stops must not fall"));
                }
            }
            if let Some(c) = &m.range.colour {
                within("range.colour.hue", c.hue, 0.0, 360.0)?;
                within("range.colour.width", c.width, 0.0, 180.0)?;
                within("range.colour.soft", c.soft, 0.0, 180.0)?;
            }
            if !(1..=MAX_PARTS).contains(&m.parts.len()) {
                return Err(invalid(&at("parts"), "needs 1 to 6 parts"));
            }
            for (j, p) in m.parts.iter_mut().enumerate() {
                let part = |field: &str| format!("parts[{j}].{field}");
                if j == 0 && p.op != PartOp::Add {
                    return Err(invalid(&at(&part("op")), "the first part must be add"));
                }
                for (name, v, lo, hi) in shape_nums(&mut p.shape) {
                    within(&part(&format!("shape.{name}")), *v, lo, hi)?;
                }
                match &p.shape {
                    MaskShape::Linear { x0, y0, x1, y1 } if (x0, y0) == (x1, y1) => {
                        return Err(invalid(
                            &at(&part("shape.linear")),
                            "the two ends must differ",
                        ));
                    }
                    MaskShape::Linear { .. } | MaskShape::Radial { .. } => {}
                    shape @ (MaskShape::Subject { model } | MaskShape::Sky { model }) => {
                        let ok = (1..=64).contains(&model.len())
                            && model.bytes().all(|b| {
                                b.is_ascii_lowercase()
                                    || b.is_ascii_digit()
                                    || matches!(b, b'-' | b'_' | b'.')
                            });
                        if !ok {
                            let sky = matches!(shape, MaskShape::Sky { .. });
                            let kind = if sky { "sky" } else { "subject" };
                            return Err(invalid(
                                &at(&part(&format!("shape.{kind}.model"))),
                                "must be a model id: a-z 0-9 - _ ., at most 64 bytes",
                            ));
                        }
                    }
                    MaskShape::Brush { strokes: list } => {
                        strokes += list.len();
                        for (k, s) in list.iter().enumerate() {
                            let stroke =
                                |field: &str| part(&format!("shape.brush.strokes[{k}].{field}"));
                            within(&stroke("r"), s.r, 0.001, 0.25)?;
                            within(&stroke("soft"), s.soft, 0.0, 1.0)?;
                            if s.pts.is_empty() || s.pts.len() % 2 != 0 {
                                return Err(invalid(&at(&stroke("pts")), "needs pairs of x, y"));
                            }
                            if s.pts.iter().any(|p| *p > STROKE_GRID) {
                                return Err(invalid(&at(&stroke("pts")), "must be 0 to 4095"));
                            }
                            points += s.pts.len() / 2;
                        }
                    }
                    MaskShape::Lasso { loops } => {
                        strokes += loops.len();
                        for (k, l) in loops.iter().enumerate() {
                            let pts = at(&part(&format!("shape.lasso.loops[{k}].pts")));
                            if l.pts.len() < 6 || l.pts.len() % 2 != 0 {
                                return Err(invalid(&pts, "needs three or more pairs of x, y"));
                            }
                            if l.pts.iter().any(|p| *p > STROKE_GRID) {
                                return Err(invalid(&pts, "must be 0 to 4095"));
                            }
                            points += l.pts.len() / 2;
                        }
                    }
                }
            }
        }
        if strokes > MAX_STROKES {
            return Err(invalid(
                "local.masks",
                "at most 400 brush strokes and lasso loops",
            ));
        }
        if points > MAX_STROKE_POINTS {
            return Err(invalid(
                "local.masks",
                "at most 8000 brush and lasso points",
            ));
        }
        Ok(())
    }
}
