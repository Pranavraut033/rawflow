// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 edit document (spec S01 §3.1–3.3, §3.5, §3.6): strict parse, validation, canonical JSON, `set`,
//! the `EditError` enum of the whole library and the bridge to the unchanged v1 pipeline (`to_v1`).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::look as v1;
use crate::look::{Curves, Params};
use crate::presets;
use crate::render::Look;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub mod curve;
pub use curve::{curve_edit, CurveChannel, CurveEdit, CurveOp};
pub(crate) mod describe;
mod fine;
pub use fine::{
    blend_of, fine_tune, fine_tune_ops, Blend, FineField, FineTune, PresetCurve, Seed, PHOTO_ONLY,
};
pub mod local;
pub use local::{
    HueRange, Local, LocalAdjust, LocalMask, MaskLoop, MaskPart, MaskRange, MaskShape, MaskStroke,
    PartOp,
};
mod quick;
pub use quick::{prefer_pair, quick_edit, PreferPair, PreferSide, QuickEdit};
mod masks;
pub use masks::{local_edit, LocalEdit, LocalOp, LocalRoom};

/// The document of a photo that has none stored (S01 §2.4).
pub const IMPLICIT_PRESET: &str = "true-natural@1.0.0";
/// The newest document version this build reads and writes (S01 §2.7).
pub const VERSION: u32 = 3;
/// Largest version 2 document, in bytes (S01 §3.1).
pub const MAX_BYTES: usize = 64 * 1024;
/// Largest version 3 document, in bytes: one with every mask, stroke and point the limits of `local` allow fits.
pub const MAX_BYTES_V3: usize = 160 * 1024;

fn max_bytes(v: u32) -> usize {
    if v < 3 {
        MAX_BYTES
    } else {
        MAX_BYTES_V3
    }
}

fn check_size(len: usize, v: u32) -> Result<(), EditError> {
    let max = max_bytes(v);
    if len > max {
        return Err(invalid("$", &format!("over {} KiB", max / 1024)));
    }
    Ok(())
}

pub fn implicit() -> EditDoc {
    EditDoc {
        preset: Some(IMPLICIT_PRESET.to_string()),
        ..Default::default()
    }
}

/// The "before" document (S05 §2.14): the implicit document with `doc`'s geometry and optics ops
/// kept, so before and after line up. A newer or unreadable stored document has no `EditDoc`; its
/// before is `implicit()` (S05-A42), which the caller passes instead.
pub fn before_doc(doc: &EditDoc) -> EditDoc {
    let mut b = implicit();
    b.ops = doc
        .ops
        .iter()
        .filter(|o| matches!(o, Op::Geometry(_) | Op::Optics(_)))
        .cloned()
        .collect();
    b
}

// ---------- groups (S05 §3.2) ----------

/// A set of fields that paste and reset move together. Every field of S01 §3.1–3.2 is in exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Preset,
    Light,
    Wb,
    Colour,
    Detail,
    Effects,
    Geometry,
    Optics,
    Normalize,
    Retouch,
    Local,
}

impl Group {
    /// The groups pasted by default: the "yes" rows of S05 §3.2, in table order.
    pub const PASTE_DEFAULT: [Group; 6] = [
        Group::Preset,
        Group::Light,
        Group::Wb,
        Group::Colour,
        Group::Detail,
        Group::Effects,
    ];

    /// A group id as written in S05 §3.2; anything else is `E_ARG`.
    pub fn parse(name: &str) -> Result<Group, EditError> {
        serde_json::from_value(Value::String(name.to_string())).map_err(|_| EditError::Arg {
            name: name.to_string(),
            why: "not a group; use preset, light, wb, colour, detail, effects, geometry, optics, normalize, retouch or local".to_string(),
        })
    }
}

macro_rules! op_of {
    ($get:ident, $put:ident, $var:ident, $ty:ty) => {
        fn $get(d: &EditDoc) -> $ty {
            d.ops
                .iter()
                .find_map(|o| match o {
                    Op::$var(x) => Some(x.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        }

        /// Replaces the op; an op with no field left is dropped.
        fn $put(d: &mut EditDoc, v: $ty) {
            d.ops.retain(|o| !matches!(o, Op::$var(_)));
            if v != <$ty>::default() {
                d.ops.push(Op::$var(v));
            }
            d.v = d.min_version();
        }
    };
}

op_of!(basic_of, put_basic, Basic, Basic);
op_of!(curve_of_doc, put_curve, Curve, Curve);
op_of!(detail_of, put_detail, Detail, Detail);
op_of!(effects_of, put_effects, Effects, Effects);
op_of!(optics_of, put_optics, Optics, Optics);
op_of!(geometry_of, put_geometry, Geometry, Geometry);
op_of!(retouch_of, put_retouch, Retouch, Retouch);
op_of!(local_of, put_local, Local, Local);

/// For every field of group `g`, `dst` takes `src`'s value; a field absent in `src` becomes absent
/// in `dst` (S05 §2.8). The one field-to-group table: paste and reset both use it.
pub(crate) fn copy_group(dst: &mut EditDoc, src: &EditDoc, g: Group) {
    match g {
        Group::Preset => {
            dst.preset = src.preset.clone();
            dst.strength = src.strength;
        }
        Group::Light => {
            let (mut b, s) = (basic_of(dst), basic_of(src));
            b.exposure_ev = s.exposure_ev;
            b.contrast = s.contrast;
            b.skew = s.skew;
            b.highlights = s.highlights;
            b.shadows = s.shadows;
            b.whites = s.whites;
            b.blacks = s.blacks;
            put_basic(dst, b);
            put_curve(dst, curve_of_doc(src));
        }
        Group::Wb => {
            let (mut b, s) = (basic_of(dst), basic_of(src));
            b.temp = s.temp;
            b.tint = s.tint;
            b.wb_preset = s.wb_preset;
            b.wb_pick = s.wb_pick;
            put_basic(dst, b);
            let mut n = dst.normalize.take().unwrap_or_default();
            n.auto_wb = src.normalize.as_ref().and_then(|m| m.auto_wb);
            dst.normalize = Some(n);
        }
        Group::Colour => {
            let (mut b, s) = (basic_of(dst), basic_of(src));
            b.saturation = s.saturation;
            b.vibrance = s.vibrance;
            b.hsl = s.hsl;
            b.split_tone = s.split_tone;
            b.monochrome = s.monochrome;
            put_basic(dst, b);
        }
        Group::Detail => put_detail(dst, detail_of(src)),
        Group::Effects => put_effects(dst, effects_of(src)),
        Group::Geometry => put_geometry(dst, geometry_of(src)),
        Group::Optics => put_optics(dst, optics_of(src)),
        Group::Retouch => put_retouch(dst, retouch_of(src)),
        Group::Local => put_local(dst, local_of(src)),
        Group::Normalize => {
            let mut n = dst.normalize.take().unwrap_or_default();
            let s = src.normalize.clone().unwrap_or_default();
            n.exposure_target_ev = s.exposure_target_ev;
            n.subject_lift = s.subject_lift;
            dst.normalize = Some(n);
        }
    }
    if dst.normalize == Some(Normalize::default()) {
        dst.normalize = None;
    }
    dst.ops.sort_by_key(Op::rank);
}

/// `doc` with the fields of group `g` removed (S05 §2.4). Colour takes `wb` with it (a panel header resets through
/// `reset_section`); Light takes subject light, which is a Light control but is pasted with `normalize`. `preset` and
/// the rest of `normalize` are left to "Reset all".
pub fn reset_group(doc: &EditDoc, g: Group) -> EditDoc {
    let none = EditDoc::default();
    let mut out = doc.clone();
    match g {
        Group::Preset | Group::Normalize => {}
        Group::Colour => {
            copy_group(&mut out, &none, Group::Wb);
            copy_group(&mut out, &none, Group::Colour);
        }
        Group::Light => {
            if let Some(n) = &mut out.normalize {
                n.subject_lift = None;
            }
            // Drops a `normalize` left empty.
            copy_group(&mut out, &none, Group::Light);
        }
        g => copy_group(&mut out, &none, g),
    }
    out
}

/// The Reset of a panel section's header (S05 §2.4): `reset_group`, but Colour keeps white balance, which has a
/// section of its own, and White balance keeps `auto_wb`: Auto sets it and no control shows it, so nothing in the
/// section could bring it back.
pub fn reset_section(doc: &EditDoc, g: Group) -> EditDoc {
    if !matches!(g, Group::Colour | Group::Wb) {
        return reset_group(doc, g);
    }
    let none = EditDoc {
        normalize: doc.normalize.clone(),
        ..Default::default()
    };
    let mut out = doc.clone();
    copy_group(&mut out, &none, g);
    out
}

/// The ids of the panel sections the photo has values of its own in: those whose header Reset would change it. So a
/// curve and a photo-only value count, and a stored default or Auto's `auto_wb` does not.
pub fn edited_sections(doc: &EditDoc) -> Vec<String> {
    let canon = doc.canonical();
    panel()
        .sections
        .into_iter()
        .map(|s| s.id)
        .filter(|id| Group::parse(id).is_ok_and(|g| reset_section(&canon, g).canonical() != canon))
        .collect()
}

/// `doc` turned by `quarter_turns` × 90° clockwise (negative: anticlockwise), as the rotate buttons and ⌘[ / ⌘]
/// (S10-A34). 0° is stored absent and an emptied geometry op is dropped; flips and straighten unchanged. The crop turns
/// with the picture, each clockwise quarter turn mapping [x, y, w, h] to [1−y−h, x, h, w].
pub fn rotate_by(doc: &EditDoc, quarter_turns: i32) -> EditDoc {
    let mut out = doc.clone();
    let mut g = geometry_of(&out);
    let cur = g.rotate.unwrap_or(0) / 90 % 4; // a parsed doc holds 0/90/180/270
    let turns = quarter_turns.rem_euclid(4) as u32; // 0..=3: no overflow
                                                    // rotate comes before the flips in the chain, so under one flip the stored turn runs the other way
    let stored = if g.flip_h.unwrap_or(false) ^ g.flip_v.unwrap_or(false) {
        (4 - turns) % 4
    } else {
        turns
    };
    let next = (cur + stored) % 4 * 90;
    g.rotate = (next != 0).then_some(next);
    if let Some(mut c) = g.crop {
        for _ in 0..turns {
            let [x, y, w, h] = c;
            c = [round4(1.0 - y - h), x, h, w];
        }
        g.crop = Some(c);
    }
    put_geometry(&mut out, g);
    out.ops.sort_by_key(Op::rank);
    out
}

/// Which part of the crop frame a nudge moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CropHandle {
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// `crop` must validate as `geometry.crop` (S01 §3.1): `E_DOC_INVALID` / `E_DOC_RANGE` otherwise.
fn validate_crop(crop: [f64; 4]) -> Result<(), EditError> {
    let mut d = EditDoc::default();
    put_geometry(
        &mut d,
        Geometry {
            crop: Some(crop),
            ..Default::default()
        },
    );
    d.validate()
}

/// `geometry.crop` after moving `handle` by (`dx`, `dy`), fractions of the straightened picture (S10 §2.7.3). Stays in
/// 0..1 and at least `range("geometry.crop.w").0` wide/high; Left/Top keep the far edge; Move keeps the size; values on
/// the 1e-4 grid (unless the given size is off it: the origin then gives way to keep the far edge in); the other axis's
/// delta is ignored; the result always validates. A corner is its two edges at once: `dx` acts as for Left/Right and `dy`
/// as for Top/Bottom, so `crop_nudge(r, TopLeft, dx, dy)` is `[L.x, T.y, L.w, T.h]` with `L` = Left by `dx` and `T` =
/// Top by `dy`. `rect` must be a valid crop.
pub fn crop_nudge(
    rect: [f64; 4],
    handle: CropHandle,
    dx: f64,
    dy: f64,
) -> Result<[f64; 4], EditError> {
    use CropHandle::{BottomLeft, BottomRight, TopLeft, TopRight};
    validate_crop(rect)?;
    let min = range("geometry.crop.w").0;
    // Never `f64::clamp`: lo > hi is possible on valid input.
    let clamp = |n: f64, lo: f64, hi: f64| n.max(lo).min(hi);
    let [x, y, w, h] = rect;
    let (mut x, nw) = match handle {
        CropHandle::Move => (round4(clamp(x + dx, 0.0, 1.0 - w)), w),
        CropHandle::Left | TopLeft | BottomLeft => {
            let nx = clamp(x + dx, 0.0, x + w - min);
            (round4(nx), round4(w - (nx - x)))
        }
        CropHandle::Right | TopRight | BottomRight => (x, round4(clamp(w + dx, min, 1.0 - x))),
        CropHandle::Top | CropHandle::Bottom => (x, w),
    };
    let (mut y, h) = match handle {
        CropHandle::Move => (round4(clamp(y + dy, 0.0, 1.0 - h)), h),
        CropHandle::Top | TopLeft | TopRight => {
            let ny = clamp(y + dy, 0.0, y + h - min);
            (round4(ny), round4(h - (ny - y)))
        }
        CropHandle::Bottom | BottomLeft | BottomRight => (y, round4(clamp(h + dy, min, 1.0 - y))),
        CropHandle::Left | CropHandle::Right => (y, h),
    };
    let w = nw;
    // Rounding the size can push the far edge past 1 (by less than 1e-4): the origin gives way.
    if x + w > 1.0 {
        x = (1.0 - w).max(0.0);
    }
    if y + h > 1.0 {
        y = (1.0 - h).max(0.0);
    }
    debug_assert!(
        validate_crop([x, y, w, h]).is_ok(),
        "nudged crop does not validate"
    );
    Ok([x, y, w, h])
}

/// One axis of a locked nudge: `Some(true)` = Left/Top moves (far edge fixed), `Some(false)` = Right/Bottom moves,
/// `None` = not touched (kept about its centre).
type Edge = Option<bool>;

/// `crop_nudge` keeping the crop-fraction ratio `frac` = w/h (S10 §2.7.3 Lock). A rect more than 2e-3 off `frac` is
/// first made `crop_fit(rect, frac)`. Move is `crop_nudge`'s. An edge handle scales the rect by the new length of its
/// axis, a corner by whichever axis moved further; both sides then come from `frac`, so the ratio does not drift (within
/// 1e-3). The edge(s) opposite the handle stay put (within 1e-4: the derived sides are cut to fit the room, and a
/// far-edge origin is put on the 1e-4 grid); the other axis of an edge handle keeps its centre. `frac` outside
/// 0.05..20 is `E_DOC_RANGE`; `rect` must be a valid crop.
pub fn crop_nudge_lock(
    rect: [f64; 4],
    handle: CropHandle,
    dx: f64,
    dy: f64,
    frac: f64,
) -> Result<[f64; 4], EditError> {
    use CropHandle::{BottomLeft, BottomRight, TopLeft, TopRight};
    validate_crop(rect)?;
    check_frac(frac)?;
    let m = range("geometry.crop.w").0;
    let [_, _, rw, rh] = rect;
    let rect = if ((rw / rh) / frac - 1.0).abs() > 2e-3 {
        crop_fit(rect, frac)?
    } else {
        rect
    };
    let (hx, hy): (Edge, Edge) = match handle {
        CropHandle::Move => return crop_nudge(rect, handle, dx, dy),
        CropHandle::Left => (Some(true), None),
        CropHandle::Right => (Some(false), None),
        CropHandle::Top => (None, Some(true)),
        CropHandle::Bottom => (None, Some(false)),
        TopLeft => (Some(true), Some(true)),
        TopRight => (Some(false), Some(true)),
        BottomLeft => (Some(true), Some(false)),
        BottomRight => (Some(false), Some(false)),
    };
    let [x, y, w, h] = rect;
    let scale = |near: bool, d: f64, side: f64| (if near { side - d } else { side + d }) / side;
    // The scale of each moved axis; a corner takes the one further from 1 (a tie goes to x).
    let t = hx
        .map(|a| scale(a, dx, w))
        .into_iter()
        .chain(hy.map(|b| scale(b, dy, h)))
        .fold(1.0, |best: f64, v| {
            if (v - 1.0).abs() > (best - 1.0).abs() {
                v
            } else {
                best
            }
        });
    // How far an axis can grow: a far-edge axis up to the picture border behind the fixed edge, a centred one both ways.
    let room = |edge: Edge, o: f64, side: f64| match edge {
        Some(true) => o + side,
        Some(false) => 1.0 - o,
        None => 2.0 * (o + side / 2.0).min(1.0 - (o + side / 2.0)),
    };
    let (rx, ry) = (room(hx, x, w), room(hy, y, h));
    let lo = (m / w).max(m / h);
    let t = t.max(lo);
    // Both sides come from `frac` off the longer side `l`; `l` is cut so the derived sides fit their room.
    let wide = w >= h;
    let sides = |l: f64| {
        if wide {
            (l, round4(l / frac).max(m).min(1.0))
        } else {
            (round4(l * frac).max(m).min(1.0), l)
        }
    };
    let floor4 = |v: f64| (v * 10_000.0 + 1e-9).floor() / 10_000.0;
    let mut l = round4(if wide { w } else { h } * t);
    l = l.min(floor4(if wide {
        rx.min(ry * frac)
    } else {
        ry.min(rx / frac)
    }));
    let (mut nw, mut nh) = sides(l);
    // Rounding the derived side can still overshoot by 1e-4: step the longer side down (a few steps at most).
    while (nw > rx + 1e-12 || nh > ry + 1e-12) && l > m {
        l = round4(l - 1e-4);
        (nw, nh) = sides(l);
    }
    let origin = |edge: Edge, o: f64, side: f64, ns: f64| {
        let n = match edge {
            Some(true) => round4(o + side - ns),
            Some(false) => o,
            None => round4(o + side / 2.0 - ns / 2.0),
        };
        n.max(0.0).min(1.0 - ns)
    };
    let out = [origin(hx, x, w, nw), origin(hy, y, h, nh), nw, nh];
    debug_assert!(validate_crop(out).is_ok(), "locked crop does not validate");
    Ok(out)
}

/// `frac` (a crop's w/h) must lie in 0.05..20: `E_DOC_RANGE` otherwise.
fn check_frac(frac: f64) -> Result<(), EditError> {
    let (lo, hi) = (range("geometry.crop.w").0, 20.0);
    if (lo..=hi).contains(&frac) {
        Ok(())
    } else {
        Err(EditError::DocRange {
            path: "geometry.crop.ratio".to_string(),
            value: frac,
            lo,
            hi,
        })
    }
}

/// The largest rect with w/h = `frac` centred in `rect` (S10 §2.7.3 ratio menu), on the 1e-4 grid, ratio within 1e-3;
/// a side under `range("geometry.crop.w").0` grows about the centre to it, then the rect shifts inside 0..1. `frac`
/// outside 0.05..20 is `E_DOC_RANGE`; `rect` must be a valid crop.
pub fn crop_fit(rect: [f64; 4], frac: f64) -> Result<[f64; 4], EditError> {
    validate_crop(rect)?;
    check_frac(frac)?;
    let m = range("geometry.crop.w").0;
    let [x, y, w, h] = rect;
    let (mut nw, mut nh) = if h * frac < w {
        let nh = round4(h);
        (round4(nh * frac), nh)
    } else {
        (round4(w), round4(w / frac))
    };
    if nw.min(nh) < m {
        // frac is in 0.05..20, so the other side comes out at most 1.
        if nw <= nh {
            (nw, nh) = (m, round4(m / frac).min(1.0));
        } else {
            (nw, nh) = (round4(m * frac).min(1.0), m);
        }
    }
    let at = |o: f64, side: f64, ns: f64| round4(o + side / 2.0 - ns / 2.0).max(0.0).min(1.0 - ns);
    Ok([at(x, w, nw), at(y, h, nh), nw, nh])
}

/// The ratio menu (S10 §2.7.3): id and label.
pub const CROP_RATIOS: [(&str, &str); 13] = [
    ("free", "Free"),
    ("original", "Original"),
    ("1:1", "1:1"),
    ("4:5", "4:5"),
    ("5:4", "5:4"),
    ("3:4", "3:4"),
    ("4:3", "4:3"),
    ("2:3", "2:3"),
    ("3:2", "3:2"),
    ("9:16", "9:16"),
    ("16:9", "16:9"),
    ("5:7", "5:7"),
    ("7:5", "7:5"),
];

/// One entry of the crop ratio menu (S10 §2.7.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CropRatio {
    /// One of `CROP_RATIOS`.
    pub id: String,
    pub label: String,
    /// w/h in crop fractions (a shape in pixels divided by the picture's aspect); None for Free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub frac: Option<f64>,
}

/// The crop fraction w/h of ratio `id` on a picture of pixel aspect `aspect` (iw/ih of the straightened picture):
/// "original" is 1.0, "a:b" is (a/b)/aspect, "free" and unknown ids have none.
fn ratio_frac(id: &str, aspect: f64) -> Option<f64> {
    if id == "original" {
        return Some(1.0);
    }
    let (a, b) = id.split_once(':')?;
    Some((a.parse::<f64>().ok()? / b.parse::<f64>().ok()?) / aspect)
}

/// The menu for a picture of pixel aspect `aspect` (S10 §2.7.3): `CROP_RATIOS` in order, each with its crop fraction;
/// entries whose fraction falls outside 0.05..20 are left out.
pub fn crop_ratios(aspect: f64) -> Vec<CropRatio> {
    CROP_RATIOS
        .iter()
        .filter_map(|&(id, label)| {
            let frac = ratio_frac(id, aspect);
            (id == "free" || frac.is_some_and(|f| check_frac(f).is_ok())).then(|| CropRatio {
                id: id.to_string(),
                label: label.to_string(),
                frac,
            })
        })
        .collect()
}

/// A swapped crop (S10 §2.7.3): the new rect and the ratio id that now applies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CropSwap {
    pub rect: [f64; 4],
    pub ratio: String,
}

/// Swap the orientation of a crop (S10 §2.7.3): "a:b" becomes "b:a" (crop fraction (b/a)/`aspect`); "free" keeps its
/// id and takes the inverted pixel shape, 1/((w/h)·aspect²); "original" and "1:1" are unchanged. The new rect is the
/// largest at the new fraction that fits 0..1, centred on `rect`'s centre, then shifted inside. An id not in
/// `CROP_RATIOS` is `E_DOC_INVALID`; a new fraction outside 0.05..20 is `E_DOC_RANGE`; `rect` must be a valid crop.
pub fn crop_swap(rect: [f64; 4], ratio: &str, aspect: f64) -> Result<CropSwap, EditError> {
    validate_crop(rect)?;
    if !CROP_RATIOS.iter().any(|&(id, _)| id == ratio) {
        return Err(invalid("ratio", "not a crop ratio"));
    }
    let [x, y, w, h] = rect;
    let (id, frac) = match ratio {
        "original" | "1:1" => {
            return Ok(CropSwap {
                rect,
                ratio: ratio.to_string(),
            })
        }
        "free" => ("free".to_string(), 1.0 / ((w / h) * aspect * aspect)),
        _ => {
            let (a, b) = ratio
                .split_once(':')
                .ok_or_else(|| invalid("ratio", "not a crop ratio"))?;
            let id = format!("{b}:{a}");
            let frac = ratio_frac(&id, aspect).unwrap_or(f64::NAN);
            (id, frac)
        }
    };
    check_frac(frac)?;
    let [_, _, nw, nh] = crop_fit([0.0, 0.0, 1.0, 1.0], frac)?;
    let at = |o: f64, side: f64, ns: f64| round4(o + side / 2.0 - ns / 2.0).max(0.0).min(1.0 - ns);
    Ok(CropSwap {
        rect: [at(x, w, nw), at(y, h, nh), nw, nh],
        ratio: id,
    })
}

/// The `CROP_RATIOS` id (never "free") whose crop fraction is `rect`'s w/h within 1e-3 (relative) on a picture of pixel
/// aspect `aspect`; the first match in menu order, so "original" wins over a ratio that equals it. None for a free shape.
pub fn crop_ratio_of(rect: [f64; 4], aspect: f64) -> Option<String> {
    let [_, _, w, h] = rect;
    CROP_RATIOS
        .iter()
        .filter(|&&(id, _)| id != "free")
        .find(|&&(id, _)| ratio_frac(id, aspect).is_some_and(|f| ((w / h) / f - 1.0).abs() <= 1e-3))
        .map(|&(id, _)| id.to_string())
}

/// A nudged crop and the ratio id its shape matches (`crop_ratio_of`, or the one it snapped to).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CropNudge {
    pub rect: [f64; 4],
    pub ratio: Option<String>,
}

/// `crop_nudge`, then (when `snap` and `handle` is not Move) a gentle snap to the nearest ratio of the menu: when the
/// pixel shape (w/h)·`aspect` is within 2% of it (nearest in log space, "free" skipped), only the axis that moved is
/// changed, keeping the far edge (within 1e-4); a corner changes the axis that moved less. The snap is skipped when
/// it would leave 0..1 or go under the minimum size. `ratio` is the snapped id, else `crop_ratio_of` the result.
pub fn crop_nudge_snap(
    rect: [f64; 4],
    handle: CropHandle,
    dx: f64,
    dy: f64,
    aspect: f64,
    snap: bool,
) -> Result<CropNudge, EditError> {
    use CropHandle::{BottomLeft, BottomRight, TopLeft, TopRight};
    let r = crop_nudge(rect, handle, dx, dy)?;
    let [x, y, w, h] = r;
    let none = |r: [f64; 4]| CropNudge {
        rect: r,
        ratio: crop_ratio_of(r, aspect),
    };
    if !snap || handle == CropHandle::Move {
        return Ok(none(r));
    }
    let px = (w / h) * aspect;
    let best = CROP_RATIOS
        .iter()
        .filter(|&&(id, _)| id != "free")
        .filter_map(|&(id, _)| {
            let frac = ratio_frac(id, aspect).filter(|f| check_frac(*f).is_ok())?;
            Some((id, frac, (px / (frac * aspect)).ln().abs()))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let Some((id, frac, _)) = best.filter(|b| (px / (b.1 * aspect) - 1.0).abs() <= 0.02) else {
        return Ok(none(r));
    };
    let min = range("geometry.crop.w").0;
    let (left, top) = (
        matches!(handle, CropHandle::Left | TopLeft | BottomLeft),
        matches!(handle, CropHandle::Top | TopLeft | TopRight),
    );
    let along_x = match handle {
        CropHandle::Left | CropHandle::Right => true,
        CropHandle::Top | CropHandle::Bottom => false,
        TopLeft | TopRight | BottomLeft | BottomRight => (w - rect[2]).abs() <= (h - rect[3]).abs(),
        CropHandle::Move => return Ok(none(r)),
    };
    let s = if along_x {
        let nw = round4(h * frac);
        let nx = if left { round4(x + w - nw) } else { x };
        [nx, y, nw, h]
    } else {
        let nh = round4(w / frac);
        let ny = if top { round4(y + h - nh) } else { y };
        [x, ny, w, nh]
    };
    let fits = s[0] >= 0.0
        && s[1] >= 0.0
        && s[0] + s[2] <= 1.0
        && s[1] + s[3] <= 1.0
        && s[2] >= min
        && s[3] >= min;
    if !fits || validate_crop(s).is_err() {
        return Ok(none(r));
    }
    Ok(CropNudge {
        rect: s,
        ratio: Some(id.to_string()),
    })
}

/// `doc` flipped on one axis (`horizontal`: `geometry.flip_h`, else `flip_v`; a set flag is removed): the crop mirrors
/// with the picture, x → 1−x−w or y → 1−y−h, so it keeps its place on the picture.
pub fn flip_by(doc: &EditDoc, horizontal: bool) -> EditDoc {
    let mut out = doc.clone();
    let mut g = geometry_of(&out);
    if let Some([x, y, w, h]) = g.crop {
        g.crop = Some(if horizontal {
            [round4(1.0 - x - w), y, w, h]
        } else {
            [x, round4(1.0 - y - h), w, h]
        });
    }
    g.straighten = g.straighten.map(|s| 0.0 - s); // 0.0 - s: a stored 0 stays +0
    let flag = if horizontal {
        &mut g.flip_h
    } else {
        &mut g.flip_v
    };
    *flag = (!flag.unwrap_or(false)).then_some(true);
    put_geometry(&mut out, g);
    out.ops.sort_by_key(Op::rank);
    out
}

/// The history label of an entry (S05 §3.4). `origin` is the history row's text, which has more
/// values than `library::Origin` (`snapshot`, `sync_loser`, `unreadable`, `migrate_other`).
/// `label` is the shoot, device, snapshot or version name, or the photo a paste came from; the device name falls back to `device_name`.
/// SPEC-GAP: S05 §3.4 gives no text for a missing name; "Preset", "another shoot" and "another
/// device" stand in.
pub fn origin_label(
    origin: &str,
    label: Option<&str>,
    preset_name: Option<&str>,
    device_name: Option<&str>,
) -> String {
    let device = label.or(device_name).unwrap_or("another device");
    match origin {
        "initial" => "Original".to_string(),
        "edit" => "Edit".to_string(),
        "preset" => preset_name.map_or_else(|| "Preset".to_string(), |n| format!("Preset: {n}")),
        "paste" => label.map_or_else(|| "Paste".to_string(), |n| format!("Pasted from {n}")),
        "auto" => "Auto".to_string(),
        "reset" => "Reset".to_string(),
        "migrate" => "Imported from v1".to_string(),
        "migrate_other" => format!("From shoot {}", label.unwrap_or("another shoot")),
        "snapshot" => label.unwrap_or("Snapshot").to_string(),
        "sync" => format!("Synced from {device}"),
        "sync_loser" => format!("From {device}"),
        "unreadable" => "Unreadable edit".to_string(),
        "restore" => "Restored".to_string(),
        "version" => label.map_or_else(|| "Version".to_string(), |n| format!("Version: {n}")),
        other => other.to_string(),
    }
}

// ---------- types ----------

macro_rules! opt_struct {
    ($(#[$m:meta])* $name:ident { $($f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS))]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $(
                #[serde(default, skip_serializing_if = "Option::is_none")]
                #[cfg_attr(feature = "ts", ts(optional))]
                pub $f: Option<$t>,
            )*
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AutoWb {
    Off,
    Assist,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum WbPreset {
    AsShot,
    Daylight,
    Cloudy,
    Shade,
    Tungsten,
    Fluorescent,
    Flash,
}

opt_struct!(Basic {
    exposure_ev: f64,
    temp: f64,
    tint: f64,
    contrast: f64,
    skew: f64,
    highlights: f64,
    shadows: f64,
    whites: f64,
    blacks: f64,
    saturation: f64,
    vibrance: f64,
    hsl: Hsl,
    split_tone: SplitTone,
    monochrome: bool,
    wb_preset: WbPreset,
    wb_pick: [f64; 2],
});
opt_struct!(Hsl {
    red: HslAdj,
    orange: HslAdj,
    yellow: HslAdj,
    green: HslAdj,
    aqua: HslAdj,
    blue: HslAdj,
    purple: HslAdj,
    magenta: HslAdj,
});
opt_struct!(HslAdj {
    h: f64,
    s: f64,
    l: f64,
});
opt_struct!(SplitTone {
    shadow_hue: f64,
    shadow_sat: f64,
    highlight_hue: f64,
    highlight_sat: f64,
    balance: f64,
    midtone_hue: f64,
    midtone_sat: f64,
});
opt_struct!(
    /// Points `[x, y]`, 2–16, x increasing, first x 0, last x 1.
    Curve {
        luma: Vec<[f64; 2]>,
        r: Vec<[f64; 2]>,
        g: Vec<[f64; 2]>,
        b: Vec<[f64; 2]>,
    }
);
opt_struct!(Detail {
    clarity: f64,
    clarity_edge_aware: bool,
    dehaze: f64,
    sharpen: Sharpen,
    nr: Nr,
});
opt_struct!(Sharpen {
    amount: f64,
    radius: f64,
    masking: f64,
});
opt_struct!(Nr {
    luma: f64,
    color: f64,
    detail: f64,
});
opt_struct!(Effects {
    vignette: f64,
    fade: f64,
    grain: Grain,
});
opt_struct!(Grain {
    amount: f64,
    size: f64,
});
opt_struct!(
    /// `distortion` is the camera's own correction; `distortion_amount` one set by hand, on any lens.
    Optics {
        distortion: bool,
        distortion_amount: f64,
    }
);
opt_struct!(
    /// `crop` = [x, y, w, h] as fractions of the straightened image (after rotate, flips and straighten).
    Geometry {
        rotate: u32,
        flip_h: bool,
        flip_v: bool,
        straighten: f64,
        crop: [f64; 4],
        vertical: f32,
        horizontal: f32,
    }
);

/// What a retouch spot does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SpotKind {
    /// Copies the source circle, blended so that no edge shows.
    Heal,
    /// Takes the red out of a pupil.
    RedEye,
    /// Copies the source circle as it is.
    Clone,
}

fn feather_default() -> f64 {
    0.5
}

/// One round retouch spot. Positions are fractions 0..1 of the decoded frame: sensor orientation, before the lens
/// correction and the geometry, so a crop or a turn never moves a spot off its place on the picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub kind: SpotKind,
    pub x: f64,
    pub y: f64,
    /// Radius as a fraction of the decoded width, 0.001..=0.25.
    pub r: f64,
    /// The share of the radius that is soft edge, 0..=1.
    #[serde(default = "feather_default")]
    pub feather: f64,
    /// Centre of the circle `heal` and `clone` copy from; `red_eye` has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sy: Option<f64>,
}

/// Retouch spots, applied in list order (at most `MAX_SPOTS`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Retouch {
    pub spots: Vec<Spot>,
}

/// Most spots one document holds.
pub const MAX_SPOTS: usize = 64;

opt_struct!(Normalize {
    exposure_target_ev: f64,
    auto_wb: AutoWb,
    subject_lift: f64,
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // ponytail: at most eight ops per photo; size is irrelevant
pub enum Op {
    Basic(Basic),
    Curve(Curve),
    Detail(Detail),
    Effects(Effects),
    Optics(Optics),
    Geometry(Geometry),
    Retouch(Retouch),
    Local(Local),
}

impl Op {
    /// Canonical order (S01 §3.1).
    fn rank(&self) -> u8 {
        match self {
            Op::Basic(_) => 0,
            Op::Curve(_) => 1,
            Op::Detail(_) => 2,
            Op::Effects(_) => 3,
            Op::Optics(_) => 4,
            Op::Geometry(_) => 5,
            Op::Retouch(_) => 6,
            Op::Local(_) => 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditDoc {
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub strength: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub normalize: Option<Normalize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Op>,
}

impl Default for EditDoc {
    fn default() -> Self {
        Self {
            v: 2,
            preset: None,
            strength: None,
            normalize: None,
            ops: Vec::new(),
        }
    }
}

/// A stored document as read: current, or written by a newer rawflow (kept byte for byte).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Loaded {
    Current(EditDoc),
    Newer { v: u64, raw: String },
}

// ---------- errors ----------

/// One enum for the whole library: S01 §4, S04 §4 and S05 §4. Texts: `Display`; data: `detail()`.
#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    LibraryNewer {
        version: u32,
    },
    LibraryIo {
        cause: String,
    },
    LibraryBusy,
    DocNewer {
        v: u64,
    },
    DocParse,
    PresetMissing {
        r#ref: String,
    },
    DocInvalid {
        path: String,
        why: String,
    },
    DocRange {
        path: String,
        value: f64,
        lo: f64,
        hi: f64,
    },
    Arg {
        name: String,
        why: String,
    },
    HistoryUnknown {
        seq: i64,
    },
    PhotoUnknown {
        hash: String,
    },
    MigrateRow {
        source: String,
        id: String,
        why: String,
    },
    FolderMissing {
        path: String,
    },
    FolderDenied {
        path: String,
    },
    FolderNested {
        path: String,
        parent: String,
    },
    FileUnreadable {
        path: String,
        cause: String,
    },
    FormatUnsupported {
        path: String,
    },
    BatchStale,
    /// A photo has at most five versions (S05 §2.18).
    VersionLimit,
    /// No room for another mask, shape or stroke (S01 §3.2.1); `why` is the whole sentence.
    MaskLimit {
        why: &'static str,
    },
    /// The only version of a photo cannot be deleted.
    VersionLast,
    /// A copy of the library could not be made or restored (S04 items 35-37); `why` is the whole sentence.
    LibraryCopy {
        why: String,
    },
}

fn name_of(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map_or_else(|| p.to_string(), |n| n.to_string_lossy().into_owned())
}

impl EditError {
    /// Stable code (S09 §3.4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::LibraryNewer { .. } => "E_LIBRARY_NEWER",
            Self::LibraryIo { .. } => "E_LIBRARY_IO",
            Self::LibraryBusy => "E_LIBRARY_BUSY",
            Self::DocNewer { .. } => "E_DOC_NEWER",
            Self::DocParse => "E_DOC_PARSE",
            Self::PresetMissing { .. } => "E_PRESET_MISSING",
            Self::DocInvalid { .. } => "E_DOC_INVALID",
            Self::DocRange { .. } => "E_DOC_RANGE",
            Self::Arg { .. } => "E_ARG",
            Self::HistoryUnknown { .. } => "E_HISTORY_UNKNOWN",
            Self::PhotoUnknown { .. } => "E_PHOTO_UNKNOWN",
            Self::MigrateRow { .. } => "E_MIGRATE_ROW",
            Self::FolderMissing { .. } => "E_FOLDER_MISSING",
            Self::FolderDenied { .. } => "E_FOLDER_DENIED",
            Self::FolderNested { .. } => "E_FOLDER_NESTED",
            Self::FileUnreadable { .. } => "E_FILE_UNREADABLE",
            Self::FormatUnsupported { .. } => "E_FORMAT_UNSUPPORTED",
            Self::BatchStale => "E_BATCH_STALE",
            Self::VersionLimit => "E_VERSION_LIMIT",
            Self::VersionLast => "E_VERSION_LAST",
            Self::MaskLimit { .. } => "E_MASK_LIMIT",
            Self::LibraryCopy { .. } => "E_LIBRARY_COPY",
        }
    }

    /// The named data as a JSON object (`{}` when none), keyed as the sheets name it.
    pub fn detail(&self) -> Value {
        match self {
            Self::LibraryNewer { version } => json!({ "version": version }),
            Self::LibraryIo { cause } => json!({ "cause": cause }),
            Self::LibraryCopy { why } => json!({ "why": why }),
            Self::DocNewer { v } => json!({ "v": v }),
            Self::PresetMissing { r#ref } => json!({ "ref": r#ref }),
            Self::DocInvalid { path, why } => json!({ "path": path, "why": why }),
            Self::DocRange {
                path,
                value,
                lo,
                hi,
            } => json!({ "path": path, "value": value, "lo": lo, "hi": hi }),
            Self::Arg { name, why } => json!({ "name": name, "why": why }),
            Self::HistoryUnknown { seq } => json!({ "seq": seq }),
            Self::PhotoUnknown { hash } => json!({ "hash": hash }),
            Self::MigrateRow { source, id, why } => {
                json!({ "source": source, "id": id, "why": why })
            }
            Self::FolderMissing { path }
            | Self::FolderDenied { path }
            | Self::FormatUnsupported { path } => json!({ "path": path }),
            Self::FolderNested { path, parent } => json!({ "path": path, "parent": parent }),
            Self::FileUnreadable { path, cause } => json!({ "path": path, "cause": cause }),
            Self::LibraryBusy
            | Self::DocParse
            | Self::BatchStale
            | Self::VersionLimit
            | Self::MaskLimit { .. }
            | Self::VersionLast => json!({}),
        }
    }
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LibraryNewer { .. } => write!(
                f,
                "This library was last used by a newer rawflow. Update rawflow to open it."
            ),
            Self::LibraryIo { cause } => write!(
                f,
                "The library could not be read: {cause}. Your photos are not affected."
            ),
            Self::LibraryBusy => write!(f, "Another rawflow is using the library. Try again."),
            Self::DocNewer { .. } => write!(
                f,
                "Edited in a newer rawflow. Update rawflow to edit or export this photo."
            ),
            Self::DocParse => write!(
                f,
                "This photo's edit could not be read. It is shown unedited. Reset the photo to edit it again; the old edit is kept in its history."
            ),
            Self::PresetMissing { r#ref } => {
                write!(f, "Preset {} is not installed. Shown without it.", r#ref)
            }
            Self::DocInvalid { path, why } => write!(f, "Not a valid edit: {path}: {why}."),
            Self::DocRange { path, lo, hi, .. } => {
                write!(f, "{path} must be between {lo} and {hi}.")
            }
            Self::Arg { name, why } => write!(f, "{name}: {why}."),
            Self::HistoryUnknown { .. } => write!(f, "That history entry no longer exists."),
            Self::PhotoUnknown { .. } => write!(f, "No such photo."),
            // SPEC-GAP: S01 line 218 gives the summary sentence (N shoots, M photos, K skipped), data the variant does not carry.
            Self::MigrateRow { source, id, why } => {
                write!(f, "Could not import {source}, photo {id}: {why}.")
            }
            Self::FolderMissing { path } => write!(
                f,
                "Folder {path} was not found. It is shown offline with what was last known; plug it in and open it again."
            ),
            Self::FolderDenied { .. } => write!(
                f,
                "rawflow may not read this folder. Allow it in System Settings → Privacy & Security → Files and Folders."
            ),
            Self::FolderNested { parent, .. } => write!(
                f,
                "This folder is already in the library, inside {}.",
                name_of(parent)
            ),
            Self::FileUnreadable { path, cause } => {
                write!(f, "{} could not be opened: {cause}.", name_of(path))
            }
            Self::FormatUnsupported { path } => {
                write!(f, "{} is not a supported photo format.", name_of(path))
            }
            Self::BatchStale => write!(f, "Changed since; not undone."),
            Self::VersionLimit => write!(
                f,
                "A photo can have 5 versions. Delete one to add another."
            ),
            Self::VersionLast => write!(f, "This is the photo's only version; it cannot be deleted."),
            Self::MaskLimit { why } => write!(f, "{why}"),
            Self::LibraryCopy { why } => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for EditError {}

fn invalid(path: &str, why: &str) -> EditError {
    EditError::DocInvalid {
        path: path.to_string(),
        why: why.to_string(),
    }
}

/// A short plain reason for a serde message (the raw text is not for the user).
fn reason(msg: &str) -> &'static str {
    if msg.starts_with("unknown variant") {
        "unknown op"
    } else if msg.starts_with("unknown field") {
        "unknown field"
    } else if msg.starts_with("missing field") {
        "missing field"
    } else if msg.contains("single key") {
        "an op is an object with exactly one key"
    } else {
        "wrong type"
    }
}

/// A serde message from a v1 document as `E_DOC_INVALID`; the path is the field serde names, else `$`.
fn bad(msg: &str) -> EditError {
    let path = match msg.split('`').nth(1) {
        Some(n) if msg.starts_with("unknown") => n,
        _ => "$",
    };
    invalid(path, reason(msg))
}

/// Path segment of a document: an object key, or an element of an array (not named in the path).
enum Seg {
    Key(String),
    Elem,
}

/// Why a v2 or v3 document value does not deserialise, with the full path of the offending field:
/// descend while a single child (alone, in its chain of parents) still fails.
fn bad_doc(val: &Value, msg: &str) -> EditError {
    let (mut path, mut cur) = (Vec::<Seg>::new(), val);
    loop {
        // A spot and a mask have required fields, so one of them alone never reads: stop at the list.
        if matches!(path.last(), Some(Seg::Key(k)) if k == "spots" || k == "masks") {
            break;
        }
        let kids: Vec<(Seg, &Value)> = match cur {
            Value::Object(m) => m.iter().map(|(k, v)| (Seg::Key(k.clone()), v)).collect(),
            Value::Array(a) => a.iter().map(|v| (Seg::Elem, v)).collect(),
            _ => Vec::new(),
        };
        let mut next = None;
        for (seg, v) in kids {
            path.push(seg);
            let alone = path.iter().rev().fold(v.clone(), |acc, s| match s {
                Seg::Key(k) => Value::Object(Map::from_iter([(k.clone(), acc)])),
                Seg::Elem => Value::Array(vec![acc]),
            });
            let mut root = alone;
            if let Value::Object(m) = &mut root {
                m.insert("v".to_string(), json!(VERSION));
            }
            if serde_json::from_value::<EditDoc>(root).is_err() {
                next = Some(v);
                break;
            }
            path.pop();
        }
        match next {
            Some(v) => cur = v,
            None => break,
        }
    }
    let names: Vec<&str> = path
        .iter()
        .filter_map(|s| match s {
            Seg::Key(k) => Some(k.as_str()),
            Seg::Elem => None,
        })
        .collect();
    let at = if names.is_empty() {
        "$".to_string()
    } else {
        names.join(".")
    };
    invalid(&at, reason(msg))
}

// ---------- ranges ----------

/// Allowed range of a numeric field, by its full path (S01 §3.1–3.2).
pub(crate) fn range(p: &str) -> (f64, f64) {
    match p {
        "strength" => (0.0, 1.5),
        "normalize.subject_lift" => (-1.0, 1.5),
        "normalize.exposure_target_ev" => (-2.0, 2.0),
        "basic.exposure_ev" => (-3.0, 3.0),
        "basic.split_tone.shadow_hue"
        | "basic.split_tone.midtone_hue"
        | "basic.split_tone.highlight_hue" => (0.0, 360.0),
        "basic.split_tone.shadow_sat"
        | "basic.split_tone.midtone_sat"
        | "basic.split_tone.highlight_sat"
        | "detail.sharpen.amount"
        | "detail.sharpen.masking"
        | "detail.nr.luma"
        | "detail.nr.color"
        | "detail.nr.detail"
        | "detail.dehaze"
        | "effects.fade"
        | "effects.grain.amount" => (0.0, 100.0),
        "detail.sharpen.radius" => (0.5, 3.0),
        "effects.grain.size" => (0.5, 4.0),
        "geometry.straighten" => (-45.0, 45.0),
        "geometry.vertical" | "geometry.horizontal" => (-100.0, 100.0),
        "geometry.crop.w" | "geometry.crop.h" => (0.05, 1.0),
        _ if p.starts_with("geometry.crop.") || p.starts_with("curve.") => (0.0, 1.0),
        _ if p.starts_with("basic.wb_pick.") => (0.25, 4.0),
        _ => (-100.0, 100.0),
    }
}

/// The 0..100 add-fields: a photo's own value may go below zero, to lower a preset's value (owner 2026-12-14);
/// presets keep `range`, and `resolve_ops` floors the total at 0 (the top stays as v1 summed it, so no render changes).
const ADD_0_100: [&str; 9] = [
    "basic.split_tone.shadow_sat",
    "basic.split_tone.midtone_sat",
    "basic.split_tone.highlight_sat",
    "detail.sharpen.amount",
    "detail.nr.luma",
    "detail.nr.color",
    "detail.dehaze",
    "effects.fade",
    "effects.grain.amount",
];

/// Allowed range of a photo's own value (`EditDoc::validate`): `range`, with `ADD_0_100` widened to −100..100.
pub(crate) fn own_range(p: &str) -> (f64, f64) {
    if ADD_0_100.contains(&p) {
        (-100.0, 100.0)
    } else {
        range(p)
    }
}

type Nums = Vec<(String, f64)>;

fn n(o: &mut Nums, k: &str, v: Option<f64>) {
    if let Some(v) = v {
        o.push((k.to_string(), v));
    }
}

/// `id@version`: id `[a-z0-9-]+`, at most 80 bytes in all.
/// SPEC-GAP: S01 line 70 gives no character set for the version; taken as `[0-9A-Za-z.+_-]+`.
fn check_ref(r: &str) -> Result<(), EditError> {
    let ok = r.len() <= 80
        && r.split_once('@').is_some_and(|(id, ver)| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !ver.is_empty()
                && ver
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'_' | b'-'))
        });
    if ok {
        Ok(())
    } else {
        Err(invalid(
            "preset",
            "must be id@version, id of a-z 0-9 -, at most 80 bytes",
        ))
    }
}

impl EditDoc {
    /// The lowest version that can express the document (S01 §2.7): 3 when a field, op or enum value that came with
    /// version 3 changes something, else 2.
    pub(crate) fn min_version(&self) -> u32 {
        let set = |v: Option<f64>| v.is_some_and(|v| v != 0.0);
        let v3 = self.ops.iter().any(|op| match op {
            Op::Basic(b) => b
                .split_tone
                .as_ref()
                .is_some_and(|s| set(s.midtone_hue) || set(s.midtone_sat)),
            Op::Optics(o) => set(o.distortion_amount),
            Op::Retouch(r) => r.spots.iter().any(|s| s.kind == SpotKind::Clone),
            Op::Local(l) => !l.masks.is_empty(),
            Op::Curve(_) | Op::Detail(_) | Op::Effects(_) | Op::Geometry(_) => false,
        });
        if v3 {
            VERSION
        } else {
            2
        }
    }

    /// Every numeric field present, with its full path.
    fn nums(&self) -> Nums {
        let mut o = Vec::new();
        n(&mut o, "strength", self.strength);
        if let Some(m) = &self.normalize {
            n(&mut o, "normalize.exposure_target_ev", m.exposure_target_ev);
            n(&mut o, "normalize.subject_lift", m.subject_lift);
        }
        for op in &self.ops {
            match op {
                Op::Basic(b) => {
                    let all = [
                        ("exposure_ev", b.exposure_ev),
                        ("temp", b.temp),
                        ("tint", b.tint),
                        ("contrast", b.contrast),
                        ("skew", b.skew),
                        ("highlights", b.highlights),
                        ("shadows", b.shadows),
                        ("whites", b.whites),
                        ("blacks", b.blacks),
                        ("saturation", b.saturation),
                        ("vibrance", b.vibrance),
                    ];
                    for (k, v) in all {
                        n(&mut o, &format!("basic.{k}"), v);
                    }
                    if let Some(h) = &b.hsl {
                        let hues = [
                            ("red", &h.red),
                            ("orange", &h.orange),
                            ("yellow", &h.yellow),
                            ("green", &h.green),
                            ("aqua", &h.aqua),
                            ("blue", &h.blue),
                            ("purple", &h.purple),
                            ("magenta", &h.magenta),
                        ];
                        for (hue, a) in hues {
                            let Some(a) = a else { continue };
                            for (k, v) in [("h", a.h), ("s", a.s), ("l", a.l)] {
                                n(&mut o, &format!("basic.hsl.{hue}.{k}"), v);
                            }
                        }
                    }
                    if let Some(s) = &b.split_tone {
                        let all = [
                            ("shadow_hue", s.shadow_hue),
                            ("shadow_sat", s.shadow_sat),
                            ("highlight_hue", s.highlight_hue),
                            ("highlight_sat", s.highlight_sat),
                            ("balance", s.balance),
                            ("midtone_hue", s.midtone_hue),
                            ("midtone_sat", s.midtone_sat),
                        ];
                        for (k, v) in all {
                            n(&mut o, &format!("basic.split_tone.{k}"), v);
                        }
                    }
                    if let Some([r, b]) = b.wb_pick {
                        n(&mut o, "basic.wb_pick.r", Some(r));
                        n(&mut o, "basic.wb_pick.b", Some(b));
                    }
                }
                Op::Curve(c) => {
                    let all = [("luma", &c.luma), ("r", &c.r), ("g", &c.g), ("b", &c.b)];
                    for (name, pts) in all {
                        for (i, &[x, y]) in pts.iter().flatten().enumerate() {
                            n(&mut o, &format!("curve.{name}.{i}.x"), Some(x));
                            n(&mut o, &format!("curve.{name}.{i}.y"), Some(y));
                        }
                    }
                }
                Op::Detail(d) => {
                    n(&mut o, "detail.clarity", d.clarity);
                    n(&mut o, "detail.dehaze", d.dehaze);
                    if let Some(s) = &d.sharpen {
                        n(&mut o, "detail.sharpen.amount", s.amount);
                        n(&mut o, "detail.sharpen.radius", s.radius);
                        n(&mut o, "detail.sharpen.masking", s.masking);
                    }
                    if let Some(r) = &d.nr {
                        n(&mut o, "detail.nr.luma", r.luma);
                        n(&mut o, "detail.nr.color", r.color);
                        n(&mut o, "detail.nr.detail", r.detail);
                    }
                }
                Op::Effects(e) => {
                    n(&mut o, "effects.vignette", e.vignette);
                    n(&mut o, "effects.fade", e.fade);
                    if let Some(g) = &e.grain {
                        n(&mut o, "effects.grain.amount", g.amount);
                        n(&mut o, "effects.grain.size", g.size);
                    }
                }
                Op::Optics(x) => n(&mut o, "optics.distortion_amount", x.distortion_amount),
                // `check_spots` and `Local::check` name the spot and the mask.
                Op::Retouch(_) | Op::Local(_) => {}
                Op::Geometry(g) => {
                    n(&mut o, "geometry.straighten", g.straighten);
                    n(&mut o, "geometry.vertical", g.vertical.map(f64::from));
                    n(&mut o, "geometry.horizontal", g.horizontal.map(f64::from));
                    if let Some([x, y, w, h]) = g.crop {
                        n(&mut o, "geometry.crop.x", Some(x));
                        n(&mut o, "geometry.crop.y", Some(y));
                        n(&mut o, "geometry.crop.w", Some(w));
                        n(&mut o, "geometry.crop.h", Some(h));
                    }
                }
            }
        }
        o
    }

    /// Every rule of S01 §3.1–3.2. Runs on parse and `set`; callers run it on preset load, IPC and share code.
    pub fn validate(&self) -> Result<(), EditError> {
        if !(2..=VERSION).contains(&self.v) {
            return Err(invalid("v", "must be 2 or 3"));
        }
        if let Some(r) = &self.preset {
            check_ref(r)?;
        }
        let twice = self
            .ops
            .iter()
            .enumerate()
            .any(|(i, a)| self.ops.iter().skip(i + 1).any(|b| a.rank() == b.rank()));
        if twice {
            return Err(invalid("ops", "two ops of the same kind"));
        }
        for (path, value) in self.nums() {
            let (lo, hi) = own_range(&path);
            if !(lo..=hi).contains(&value) {
                return Err(EditError::DocRange {
                    path,
                    value,
                    lo,
                    hi,
                });
            }
        }
        for op in &self.ops {
            match op {
                Op::Curve(c) => check_curves(c)?,
                Op::Retouch(x) => check_spots(&x.spots)?,
                Op::Local(x) => x.check()?,
                Op::Geometry(g) => {
                    if g.rotate.is_some_and(|r| ![0, 90, 180, 270].contains(&r)) {
                        return Err(invalid("geometry.rotate", "must be 0, 90, 180 or 270"));
                    }
                    if let Some([x, y, w, h]) = g.crop {
                        if x + w > 1.0 + 1e-9 || y + h > 1.0 + 1e-9 {
                            return Err(invalid("geometry.crop", "x+w and y+h must be at most 1"));
                        }
                    }
                }
                _ => {}
            }
        }
        check_size(self.to_canonical_json().len(), self.min_version())
    }

    /// Read a stored or supplied document (S01 §2.7); older versions are migrated (§3.6).
    pub fn parse(s: &str) -> Result<Loaded, EditError> {
        let val: Value = serde_json::from_str(s).map_err(|_| EditError::DocParse)?;
        let Value::Object(obj) = &val else {
            return Err(EditError::DocParse);
        };
        let ver = match obj.get("v") {
            None => 1,
            Some(Value::Number(x)) => match x.as_u64() {
                Some(x @ 1..) => x,
                _ => return Err(invalid("v", "must be 1, 2 or 3")),
            },
            Some(_) => return Err(invalid("v", "must be 1, 2 or 3")),
        };
        let known = u32::try_from(ver).ok().filter(|v| *v <= VERSION);
        let Some(known) = known else {
            return Ok(Loaded::Newer {
                v: ver,
                raw: s.to_string(),
            });
        };
        check_size(s.len(), known)?;
        let mut doc: EditDoc = if known >= 2 {
            serde_json::from_value(val.clone()).map_err(|e| bad_doc(&val, &e.to_string()))?
        } else {
            from_v1(&v1::EditDoc::from_json(s).map_err(|e| bad(&e))?)?
        };
        doc.v = doc.min_version();
        doc.validate()?;
        Ok(Loaded::Current(doc))
    }

    /// Canonical JSON (S01 §3.1): the lowest version that fits, ops in fixed order, defaults omitted, explicit `auto_wb`,
    /// `sharpen.radius`, `sharpen.masking`, `nr.detail` and `grain.size` kept. Equal edits give equal bytes.
    /// Callers validate first: a non-finite number has no JSON form (debug builds assert).
    pub fn to_canonical_json(&self) -> String {
        // Cannot fail: string keys only, and finite numbers for a validated document.
        serde_json::to_string(&self.canonical()).unwrap_or_else(|e| {
            debug_assert!(false, "canonical document does not serialise: {e}");
            String::new()
        })
    }

    /// The document with ops in fixed order and every field at its default left out.
    pub(crate) fn canonical(&self) -> EditDoc {
        debug_assert!(
            self.nums().iter().all(|(_, v)| v.is_finite()),
            "canonical form of a document with a non-finite number"
        );
        let mut d = self.clone();
        d.v = d.min_version();
        d.ops.sort_by_key(Op::rank);
        for op in &mut d.ops {
            if let Op::Local(l) = op {
                *l = l.rounded();
            }
        }
        // Cannot fail (derived `Serialize`, string keys); on a bug, return the document unpruned.
        let Ok(mut root) = serde_json::to_value(&d) else {
            debug_assert!(false, "document does not serialise");
            return d;
        };
        if let Some(m) = root.as_object_mut() {
            for k in ["strength", "normalize"] {
                if m.get_mut(k).is_some_and(|x| prune(x, k)) {
                    m.remove(k);
                }
            }
            if let Some(Value::Array(ops)) = m.get_mut("ops") {
                ops.retain_mut(|op| match op.as_object_mut() {
                    Some(o) => {
                        o.retain(|k, x| !prune(x, k));
                        !o.is_empty()
                    }
                    None => true,
                });
            }
        }
        // Typed again, so keys come out in struct order and an empty `ops` is left out.
        // Cannot fail: pruning only removes optional fields of a document that was typed.
        serde_json::from_value(root).unwrap_or_else(|e| {
            debug_assert!(false, "pruned document does not parse: {e}");
            d
        })
    }

    /// `edit set`: `preset`, `strength`, `normalize.<f>`, `<op>.<path>` or a v1 bare key (S01 §3.5).
    /// The document changes only when the whole result validates.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), EditError> {
        let path = expand_key(key).ok_or_else(|| EditError::Arg {
            name: key.to_string(),
            why: "unknown key".to_string(),
        })?;
        let leaf = leaf(key, &path, value)?;
        // The caller typed `key` (maybe a v1 bare key): errors name it, not the expanded path.
        self.set_value(&path, leaf).map_err(|e| match e {
            EditError::Arg { name, why } if name == path => EditError::Arg {
                name: key.to_string(),
                why,
            },
            e => e,
        })
    }

    /// Sets the full v2 `path` (`preset`, `strength`, `normalize.<f>`, `<op>.<path>`) to `leaf`; ops back in
    /// canonical order; the whole result validated; on any error `self` is unchanged. Not pruned.
    pub(crate) fn set_value(&mut self, path: &str, leaf: Value) -> Result<(), EditError> {
        let arg = |why: &str| EditError::Arg {
            name: path.to_string(),
            why: why.to_string(),
        };
        let parts: Vec<&str> = path.split('.').collect();
        let mut root = serde_json::to_value(&*self).map_err(|e| arg(&e.to_string()))?;
        if matches!(parts.first(), Some(&("preset" | "strength" | "normalize"))) {
            put(&mut root, &parts, leaf);
        } else if let Some(m) = root.as_object_mut() {
            if let Value::Array(ops) = m.entry("ops").or_insert_with(|| json!([])) {
                let at = ops
                    .iter()
                    .position(|o| parts.first().is_some_and(|h| o.get(*h).is_some()))
                    .unwrap_or_else(|| {
                        ops.push(json!({}));
                        ops.len() - 1
                    });
                if let Some(op) = ops.get_mut(at) {
                    put(op, &parts, leaf);
                }
            }
        }
        let mut new: EditDoc = serde_json::from_value(root).map_err(|e| arg(&e.to_string()))?;
        new.ops.sort_by_key(Op::rank);
        new.v = new.min_version();
        new.validate()?;
        *self = new;
        Ok(())
    }

    /// The stored value at the full v2 `path` (same addressing as `set_value`); None when absent.
    pub(crate) fn get_value(&self, path: &str) -> Option<Value> {
        value_at(&serde_json::to_value(self).ok()?, path).cloned()
    }

    /// `self` with the fields `paths` as `src` has them; a field absent there becomes absent.
    pub(crate) fn with_fields_of(
        &self,
        src: &EditDoc,
        paths: &[&str],
    ) -> Result<EditDoc, EditError> {
        let mut out = self.clone();
        for p in paths {
            out.set_value(p, src.get_value(p).unwrap_or(Value::Null))?;
        }
        Ok(out.canonical())
    }

    /// The retouch spots, in the order they are applied.
    pub fn spots(&self) -> &[Spot] {
        self.ops
            .iter()
            .find_map(|o| match o {
                Op::Retouch(x) => Some(x.spots.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The masks, in the order the list shows.
    pub fn masks(&self) -> &[LocalMask] {
        self.ops
            .iter()
            .find_map(|o| match o {
                Op::Local(x) => Some(x.masks.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Adds `spot` at the end of the list; the document changes only when the result validates.
    pub fn add_spot(&mut self, spot: Spot) -> Result<(), EditError> {
        let mut new = self.clone();
        let mut x = retouch_of(&new);
        x.spots.push(spot);
        put_retouch(&mut new, x);
        new.validate()?;
        *self = new;
        Ok(())
    }

    /// Takes out the spot at `index` (from 0); `E_ARG` when there is none.
    pub fn remove_spot(&mut self, index: usize) -> Result<Spot, EditError> {
        let mut x = retouch_of(self);
        if index >= x.spots.len() {
            return Err(EditError::Arg {
                name: "index".to_string(),
                why: format!("no spot {index}; the photo has {}", x.spots.len()),
            });
        }
        let gone = x.spots.remove(index);
        put_retouch(self, x);
        Ok(gone)
    }
}

/// The value at the full v2 `path` of a document's JSON; None when absent.
pub(crate) fn value_at<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let head = parts.next()?;
    let mut cur = if matches!(head, "preset" | "strength" | "normalize") {
        root.get(head)?
    } else {
        root.get("ops")?
            .as_array()?
            .iter()
            .find_map(|o| o.get(head))?
    };
    for p in parts {
        cur = cur.get(p)?;
    }
    Some(cur)
}

/// Rounded to 4 decimals (the 1e-4 grid of crop and curve edits and preset blending).
pub(crate) fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn check_curves(c: &Curve) -> Result<(), EditError> {
    for (name, pts) in [("luma", &c.luma), ("r", &c.r), ("g", &c.g), ("b", &c.b)] {
        let Some(pts) = pts else { continue };
        let path = format!("curve.{name}");
        if !(2..=curve::MAX_POINTS).contains(&pts.len()) {
            return Err(invalid(&path, "needs 2 to 16 points"));
        }
        let x = |p: Option<&[f64; 2]>| p.map(|&[x, _]| x);
        if x(pts.first()) != Some(0.0) || x(pts.last()) != Some(1.0) {
            return Err(invalid(&path, "first x must be 0 and last x 1"));
        }
        // ponytail: 1e-12 slack so a step of exactly 1/1024 written in decimal is accepted.
        if pts
            .windows(2)
            .any(|w| matches!(w, [[a, _], [b, _]] if *b - *a < curve::MIN_DX - 1e-12))
        {
            return Err(invalid(&path, "x must increase by at least 1/1024"));
        }
    }
    Ok(())
}

fn check_spots(spots: &[Spot]) -> Result<(), EditError> {
    if spots.len() > MAX_SPOTS {
        return Err(invalid("retouch.spots", "at most 64 spots"));
    }
    for (i, s) in spots.iter().enumerate() {
        let at = |field: &str, why: &str| invalid(&format!("retouch.spots[{i}].{field}"), why);
        let unit = 0.0..=1.0;
        for (field, v) in [
            ("x", Some(s.x)),
            ("y", Some(s.y)),
            ("feather", Some(s.feather)),
            ("sx", s.sx),
            ("sy", s.sy),
        ] {
            // A NaN is in no range.
            if v.is_some_and(|v| !unit.contains(&v)) {
                return Err(at(field, "must be between 0 and 1"));
            }
        }
        if !(0.001..=0.25).contains(&s.r) {
            return Err(at("r", "must be between 0.001 and 0.25"));
        }
        for (field, v) in [("sx", s.sx), ("sy", s.sy)] {
            match (s.kind, v) {
                (SpotKind::Heal, None) => return Err(at(field, "heal needs a source")),
                (SpotKind::Clone, None) => return Err(at(field, "clone needs a source")),
                (SpotKind::RedEye, Some(_)) => return Err(at(field, "red_eye has no source")),
                _ => {}
            }
        }
    }
    Ok(())
}

/// True when the value (or whole object, after pruning) is at its default and can be left out.
fn prune(v: &mut Value, path: &str) -> bool {
    if let Value::Object(m) = v {
        m.retain(|k, x| !prune(x, &format!("{path}.{k}")));
        return m.is_empty();
    }
    let is = |want: &[f64]| {
        v.as_array().is_some_and(|a| {
            a.len() == want.len() && a.iter().zip(want).all(|(x, w)| x.as_f64() == Some(*w))
        })
    };
    match path {
        // Absent means "S02's default" or "the preset's": an explicit value is information.
        "detail.sharpen.radius"
        | "detail.sharpen.masking"
        | "detail.nr.detail"
        | "effects.grain.size"
        | "normalize.auto_wb" => false,
        "strength" => v.as_f64() == Some(1.0),
        "optics.distortion" => *v == Value::Bool(true),
        "geometry.crop" => is(&[0.0, 0.0, 1.0, 1.0]),
        "basic.wb_pick" => is(&[1.0, 1.0]),
        "basic.wb_preset" => *v == "as_shot",
        "retouch.spots" | "local.masks" => v.as_array().is_some_and(Vec::is_empty),
        _ if path.starts_with("curve.") => v.as_array().is_some_and(|a| {
            a.len() == 2
                && a.iter().zip([[0.0, 0.0], [1.0, 1.0]]).all(|(p, w)| {
                    p.as_array()
                        .is_some_and(|p| p.iter().zip(w).all(|(x, w)| x.as_f64() == Some(w)))
                })
        }),
        _ => *v == Value::Bool(false) || v.as_f64() == Some(0.0),
    }
}

/// A v1 bare key or a v2 path → the full v2 path.
fn expand_key(key: &str) -> Option<String> {
    let first = key.split('.').next()?;
    Some(match first {
        "preset" | "strength" | "normalize" | "basic" | "curve" | "detail" | "effects"
        | "optics" | "geometry" => key.to_string(),
        "exposure_ev" | "temp" | "tint" | "contrast" | "skew" | "highlights" | "shadows"
        | "whites" | "blacks" | "saturation" | "vibrance" | "hsl" | "split_tone" | "monochrome" => {
            format!("basic.{key}")
        }
        "clarity" | "dehaze" => format!("detail.{key}"),
        "fade" | "vignette" | "grain" => format!("effects.{key}"),
        "rotate" | "straighten" | "crop" => format!("geometry.{key}"),
        "auto_wb" | "subject_lift" => format!("normalize.{key}"),
        _ => return None,
    })
}

/// The JSON value of `value` for the field at `path`.
fn leaf(key: &str, path: &str, value: &str) -> Result<Value, EditError> {
    let arg = |why: &str| EditError::Arg {
        name: key.to_string(),
        why: why.to_string(),
    };
    let list = |s: &str| {
        s.split(',')
            .map(|x| x.trim().parse::<f64>().ok().filter(|f| f.is_finite()))
            .collect::<Option<Vec<f64>>>()
    };
    match path {
        "preset" | "basic.wb_preset" | "normalize.auto_wb" => Ok(json!(value)),
        "geometry.rotate" => value
            .trim()
            .parse::<u32>()
            .map(|r| json!(r))
            .map_err(|_| arg("must be 0, 90, 180 or 270")),
        "geometry.crop" => list(value)
            .filter(|l| l.len() == 4)
            .map(|l| json!(l))
            .ok_or_else(|| arg("use x,y,w,h")),
        "basic.wb_pick" => list(value)
            .filter(|l| l.len() == 2)
            .map(|l| json!(l))
            .ok_or_else(|| arg("use r,b")),
        p if p.starts_with("curve.") => value
            .split(';')
            .map(|pt| list(pt).filter(|l| l.len() == 2))
            .collect::<Option<Vec<_>>>()
            .map(|l| json!(l))
            .ok_or_else(|| arg("use x,y;x,y;…")),
        _ => match value {
            "true" => Ok(json!(true)),
            "false" => Ok(json!(false)),
            _ => {
                let f = value
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| arg("not a number"))?;
                if f.is_finite() {
                    Ok(json!(f))
                } else {
                    let (lo, hi) = own_range(path);
                    Err(EditError::DocRange {
                        path: path.to_string(),
                        value: f,
                        lo,
                        hi,
                    })
                }
            }
        },
    }
}

/// Set `root[parts…] = leaf`, making objects on the way.
fn put(cur: &mut Value, parts: &[&str], leaf: Value) {
    let Some((first, rest)) = parts.split_first() else {
        *cur = leaf;
        return;
    };
    if !cur.is_object() {
        *cur = Value::Object(Map::new());
    }
    if let Value::Object(m) = cur {
        put(m.entry(*first).or_insert(Value::Null), rest, leaf);
    }
}

// ---------- v1 bridge ----------

fn obj<T: Serialize>(x: &T) -> Map<String, Value> {
    match serde_json::to_value(x) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn from_map<T: serde::de::DeserializeOwned>(m: Map<String, Value>) -> Result<T, EditError> {
    serde_json::from_value(Value::Object(m)).map_err(|e| bad(&e.to_string()))
}

impl From<v1::AutoWb> for AutoWb {
    fn from(a: v1::AutoWb) -> Self {
        match a {
            v1::AutoWb::Off => Self::Off,
            v1::AutoWb::Assist => Self::Assist,
            v1::AutoWb::Full => Self::Full,
        }
    }
}

impl From<AutoWb> for v1::AutoWb {
    fn from(a: AutoWb) -> Self {
        match a {
            AutoWb::Off => Self::Off,
            AutoWb::Assist => Self::Assist,
            AutoWb::Full => Self::Full,
        }
    }
}

/// v1 (and P1 flat) → v2 (S01 §3.6): `clarity` → `detail`; `fade`, `vignette`, `grain` → `effects`.
pub(crate) fn from_v1(d: &v1::EditDoc) -> Result<EditDoc, EditError> {
    let mut basic = obj(&d.basic());
    let (mut detail, mut effects) = (Map::new(), Map::new());
    if let Some(x) = basic.remove("clarity") {
        detail.insert("clarity".to_string(), x);
    }
    for k in ["fade", "vignette", "grain"] {
        if let Some(x) = basic.remove(k) {
            effects.insert(k.to_string(), x);
        }
    }
    let mut doc = EditDoc {
        strength: d.strength,
        normalize: d.normalize.as_ref().map(|m| Normalize {
            exposure_target_ev: m.exposure_target_ev,
            auto_wb: m.auto_wb.map(Into::into),
            subject_lift: m.subject_lift,
        }),
        ..Default::default()
    };
    let (b, dt, ef): (Basic, Detail, Effects) =
        (from_map(basic)?, from_map(detail)?, from_map(effects)?);
    let g: Geometry = from_map(obj(&d.geometry()))?;
    if b != Basic::default() {
        doc.ops.push(Op::Basic(b));
    }
    if dt != Detail::default() {
        doc.ops.push(Op::Detail(dt));
    }
    if ef != Effects::default() {
        doc.ops.push(Op::Effects(ef));
    }
    if g != Geometry::default() {
        doc.ops.push(Op::Geometry(g));
    }
    Ok(doc)
}

const NEUTRAL: &str = r#"{"schema":2,"id":"neutral","name":"Neutral","version":"1.0.0","attribution":{"authors":[{"name":"rawflow"}]}}"#;

/// No adjustments, no LUT: the look of a photo with no preset, and `fine_tune`'s stand-in for a missing one.
fn neutral_look() -> Result<Look, EditError> {
    let preset = crate::preset::parse(NEUTRAL).map_err(|e| bad(&e.to_string()))?;
    Ok(Look { preset, lut: None })
}

/// The installed preset of a photo's reference. Only the id counts: the version in the reference is
/// informational (S06 §2.4, S06-A9). Read through `presets::cached`; `presets::invalidate` makes an installed or changed preset show.
fn look_for(doc: &EditDoc) -> Result<Look, EditError> {
    let Some(r) = &doc.preset else {
        return neutral_look();
    };
    let missing = || EditError::PresetMissing { r#ref: r.clone() };
    let (id, _) = r.split_once('@').ok_or_else(missing)?;
    presets::cached().get(id).cloned().ok_or_else(missing)
}

/// The v1 inputs that render `doc`: the preset's `Look` (neutral with no preset) and the v1 document.
// ponytail: v1 cannot render `curve`, `detail.sharpen`, `detail.nr`, `detail.dehaze`, `basic.wb_preset`, `basic.wb_pick`,
// the split-tone midtones, `geometry.flip_h`, `geometry.flip_v`, `optics` and `local`; they are dropped here and
// rendered from Phase 2 (S02).
pub fn to_v1(doc: &EditDoc) -> Result<(Look, v1::EditDoc), EditError> {
    doc.validate()?;
    let look = look_for(doc)?;
    // Defaults left out, so an explicit neutral value gives the same v1 document as an absent one.
    let doc = &doc.canonical();
    let (mut b, mut d, mut e, mut g) = (
        Basic::default(),
        Detail::default(),
        Effects::default(),
        Geometry::default(),
    );
    for op in &doc.ops {
        match op {
            Op::Basic(x) => b = x.clone(),
            Op::Detail(x) => d = x.clone(),
            Op::Effects(x) => e = x.clone(),
            Op::Geometry(x) => g = x.clone(),
            Op::Curve(_) | Op::Optics(_) | Op::Retouch(_) | Op::Local(_) => {}
        }
    }
    if let Some(s) = &mut b.split_tone {
        (s.midtone_hue, s.midtone_sat) = (None, None);
    }
    b.split_tone = b.split_tone.filter(|s| *s != SplitTone::default());
    let mut bm = obj(&b);
    bm.remove("wb_preset");
    bm.remove("wb_pick");
    if let Some(c) = d.clarity {
        bm.insert("clarity".to_string(), json!(c));
    }
    bm.extend(obj(&e));
    let basic: v1::Basic = from_map(bm)?;
    let mut gm = obj(&g);
    gm.remove("flip_h");
    gm.remove("flip_v");
    gm.remove("vertical");
    gm.remove("horizontal");
    let geometry: v1::Geometry = from_map(gm)?;
    let mut out = v1::EditDoc {
        v: 1,
        strength: doc.strength,
        normalize: doc.normalize.as_ref().map(|m| v1::NormalizeEdit {
            exposure_target_ev: m.exposure_target_ev,
            auto_wb: m.auto_wb.map(Into::into),
            subject_lift: m.subject_lift,
        }),
        ops: Vec::new(),
    };
    if basic != v1::Basic::default() {
        out.ops.push(v1::Op::Basic(basic));
    }
    if geometry != v1::Geometry::default() {
        out.ops.push(v1::Op::Geometry(geometry));
    }
    Ok((look, out))
}

// ---------- resolve (S01 §3.3) ----------

impl From<WbPreset> for crate::render::WbPreset {
    fn from(w: WbPreset) -> Self {
        match w {
            WbPreset::AsShot => Self::AsShot,
            WbPreset::Daylight => Self::Daylight,
            WbPreset::Cloudy => Self::Cloudy,
            WbPreset::Shade => Self::Shade,
            WbPreset::Tungsten => Self::Tungsten,
            WbPreset::Fluorescent => Self::Fluorescent,
            WbPreset::Flash => Self::Flash,
        }
    }
}

/// The `basic`, `detail` and `effects` fields of an op list as f32, absent = 0 (v1 `flat`, extended).
struct Flat {
    p: Params,
    clarity_edge_aware: Option<bool>,
    sharpen_radius: Option<f32>,
    sharpen_masking: Option<f32>,
    nr_detail: Option<f32>,
}

impl Flat {
    fn of(ops: &[Op]) -> Self {
        let f = |x: Option<f64>| x.unwrap_or(0.0) as f32;
        let (mut b, mut d, mut e) = (Basic::default(), Detail::default(), Effects::default());
        for op in ops {
            match op {
                Op::Basic(x) => b = x.clone(),
                Op::Detail(x) => d = x.clone(),
                Op::Effects(x) => e = x.clone(),
                Op::Curve(_) | Op::Optics(_) | Op::Geometry(_) | Op::Retouch(_) | Op::Local(_) => {}
            }
        }
        let mut p = Params {
            exposure_ev: f(b.exposure_ev),
            temp: f(b.temp),
            tint: f(b.tint),
            contrast: f(b.contrast),
            skew: f(b.skew),
            highlights: f(b.highlights),
            shadows: f(b.shadows),
            whites: f(b.whites),
            blacks: f(b.blacks),
            saturation: f(b.saturation),
            vibrance: f(b.vibrance),
            clarity: f(d.clarity),
            dehaze: f(d.dehaze),
            fade: f(e.fade),
            vignette: f(e.vignette),
            mono: if b.monochrome.unwrap_or(false) {
                1.0
            } else {
                0.0
            },
            ..Default::default()
        };
        if let Some(h) = &b.hsl {
            let all = [
                &h.red, &h.orange, &h.yellow, &h.green, &h.aqua, &h.blue, &h.purple, &h.magenta,
            ];
            for (out, a) in p.hsl.iter_mut().zip(all) {
                if let Some(a) = a {
                    *out = [f(a.h), f(a.s), f(a.l)];
                }
            }
        }
        if let Some(s) = &b.split_tone {
            p.split = [
                f(s.shadow_hue),
                f(s.shadow_sat),
                f(s.midtone_hue),
                f(s.midtone_sat),
                f(s.highlight_hue),
                f(s.highlight_sat),
                f(s.balance),
            ];
        }
        if let Some(g) = &e.grain {
            p.grain_amount = f(g.amount);
            p.grain_size = f(g.size);
        }
        let mut nr_detail = None;
        if let Some(n) = &d.nr {
            p.nr_luma = f(n.luma);
            p.nr_color = f(n.color);
            nr_detail = n.detail.map(|x| x as f32);
        }
        let (mut sharpen_radius, mut sharpen_masking) = (None, None);
        if let Some(s) = &d.sharpen {
            p.sharpen_amount = f(s.amount);
            sharpen_radius = s.radius.map(|r| r as f32);
            sharpen_masking = s.masking.map(|m| m as f32);
        }
        Flat {
            p,
            clarity_edge_aware: d.clarity_edge_aware,
            sharpen_radius,
            sharpen_masking,
            nr_detail,
        }
    }
}

fn curve_of(ops: &[Op]) -> Option<&Curve> {
    ops.iter().find_map(|o| match o {
        Op::Curve(c) => Some(c),
        _ => None,
    })
}

/// A curve's points as f32; the preset's are blended to the diagonal, `y' = x + k (y − x)`.
fn points(pts: &Option<Vec<[f64; 2]>>, k: f64) -> Vec<[f32; 2]> {
    pts.iter()
        .flatten()
        .map(|&[x, y]| [x as f32, (x + k * (y - x)) as f32])
        .collect()
}

fn curves(c: Option<&Curve>, k: f64) -> Curves {
    c.map_or_else(Curves::default, |c| Curves {
        luma: points(&c.luma, k),
        r: points(&c.r, k),
        g: points(&c.g, k),
        b: points(&c.b, k),
    })
}

/// The resolved parameters of `doc` over `preset` (S01 §3.3): `resolve_ops` of the preset's `look.ops`.
pub fn resolve(preset: &crate::preset::Preset, doc: &EditDoc) -> Params {
    let lut = preset.lut.as_ref().map_or(0.0, |l| l.strength as f32);
    resolve_ops(&preset.look.ops, &preset.normalize, lut, doc)
}

/// `resolve` for a preset given as ops: every field is `preset × strength + photo` (v1 arithmetic)
/// except the ones S01 §3.3 lists (hues, `grain.size`, `sharpen.radius`, `sharpen.masking`, `nr.detail`, `monochrome`,
/// curves, and the photo-only fields).
/// The totals of the `ADD_0_100` fields are floored at 0 (a photo's own value may be negative); the top is not
/// clamped, as in v1.
pub fn resolve_ops(
    preset_ops: &[Op],
    preset_normalize: &crate::preset::Normalize,
    lut_strength: f32,
    doc: &EditDoc,
) -> Params {
    let mut p = resolve_unclamped(preset_ops, preset_normalize, lut_strength, doc);
    for v in [
        &mut p.sharpen_amount,
        &mut p.nr_luma,
        &mut p.nr_color,
        &mut p.dehaze,
        &mut p.fade,
        &mut p.grain_amount,
    ] {
        *v = v.max(0.0);
    }
    for i in [1, 3, 5] {
        if let Some(v) = p.split.get_mut(i) {
            *v = v.max(0.0);
        }
    }
    p
}

/// `resolve_ops` before the `ADD_0_100` floor: the sum `preset × strength + photo`, which Fine-tune's `offset` reads.
fn resolve_unclamped(
    preset_ops: &[Op],
    preset_normalize: &crate::preset::Normalize,
    lut_strength: f32,
    doc: &EditDoc,
) -> Params {
    let s = doc.strength.unwrap_or(1.0) as f32;
    let (pa, pb) = (Flat::of(preset_ops), Flat::of(&doc.ops));
    let (a, b) = (&pa.p, &pb.p);
    let norm = doc.normalize.as_ref();
    let g = doc.ops.iter().find_map(|o| match o {
        Op::Geometry(g) => Some(g.clone()),
        _ => None,
    });
    let g = g.unwrap_or_default();
    let basic = doc.ops.iter().find_map(|o| match o {
        Op::Basic(b) => Some(b.clone()),
        _ => None,
    });
    let basic = basic.unwrap_or_default();
    let optics = doc.ops.iter().find_map(|o| match o {
        Op::Optics(x) => Some(x.clone()),
        _ => None,
    });
    let optics = optics.unwrap_or_default();
    let mut p = Params {
        exposure_target_ev: (preset_normalize.exposure_target_ev * s as f64
            + norm.and_then(|n| n.exposure_target_ev).unwrap_or(0.0))
            as f32,
        auto_wb: norm
            .and_then(|n| n.auto_wb)
            .unwrap_or(preset_normalize.auto_wb)
            .into(),
        subject_lift: norm.and_then(|n| n.subject_lift).unwrap_or(0.0) as f32,
        exposure_ev: a.exposure_ev * s + b.exposure_ev,
        temp: a.temp * s + b.temp,
        tint: a.tint * s + b.tint,
        contrast: a.contrast * s + b.contrast,
        skew: a.skew * s + b.skew,
        highlights: a.highlights * s + b.highlights,
        shadows: a.shadows * s + b.shadows,
        whites: a.whites * s + b.whites,
        blacks: a.blacks * s + b.blacks,
        saturation: a.saturation * s + b.saturation,
        vibrance: a.vibrance * s + b.vibrance,
        clarity: a.clarity * s + b.clarity,
        clarity_edge_aware: pb
            .clarity_edge_aware
            .or(pa.clarity_edge_aware)
            .unwrap_or(false),
        dehaze: a.dehaze * s + b.dehaze,
        fade: a.fade * s + b.fade,
        vignette: a.vignette * s + b.vignette,
        grain_amount: a.grain_amount * s + b.grain_amount,
        grain_size: if b.grain_size > 0.0 {
            b.grain_size
        } else {
            a.grain_size
        },
        mono: b.mono.max(a.mono * s.clamp(0.0, 1.0)),
        lut_strength: lut_strength * s,
        geometry: crate::geometry::Geometry {
            rotate: g.rotate.unwrap_or(0),
            straighten: g.straighten.unwrap_or(0.0),
            crop: g.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]),
            flip_h: g.flip_h.unwrap_or(false),
            flip_v: g.flip_v.unwrap_or(false),
            vertical: g.vertical.unwrap_or(0.0),
            horizontal: g.horizontal.unwrap_or(0.0),
            uncropped: false,
        },
        nr_luma: a.nr_luma * s + b.nr_luma,
        nr_color: a.nr_color * s + b.nr_color,
        sharpen_amount: a.sharpen_amount * s + b.sharpen_amount,
        sharpen_radius: pb
            .sharpen_radius
            .or(pa.sharpen_radius)
            .unwrap_or(Params::default().sharpen_radius),
        sharpen_masking: pb.sharpen_masking.or(pa.sharpen_masking).unwrap_or(0.0),
        nr_detail: pb
            .nr_detail
            .or(pa.nr_detail)
            .unwrap_or(Params::default().nr_detail),
        wb_pick: basic
            .wb_pick
            .map_or([1.0, 1.0], |[r, b]| [r as f32, b as f32]),
        wb_preset: basic.wb_preset.map_or(Default::default(), Into::into),
        curves_preset: curves(curve_of(preset_ops), f64::from(s.clamp(0.0, 1.0))),
        curves_photo: curves(curve_of(&doc.ops), 1.0),
        distortion: optics.distortion.unwrap_or(true),
        distortion_amount: optics.distortion_amount.unwrap_or(0.0) as f32,
        // The photo's own, never a preset's, so never scaled by strength.
        retouch: doc.spots().to_vec(),
        local: doc.masks().to_vec(),
        ..Default::default()
    };
    for ((out, x), y) in p.hsl.iter_mut().zip(&a.hsl).zip(&b.hsl) {
        *out = [x[0] * s + y[0], x[1] * s + y[1], x[2] * s + y[2]];
    }
    // Split tone: the photo's hue wins if it set one; saturations add.
    let pick = |pa: f32, pb: f32, sb: f32| if sb != 0.0 { pb } else { pa };
    p.split = [
        pick(a.split[0], b.split[0], b.split[1]),
        a.split[1] * s + b.split[1],
        pick(a.split[2], b.split[2], b.split[3]),
        a.split[3] * s + b.split[3],
        pick(a.split[4], b.split[4], b.split[5]),
        a.split[5] * s + b.split[5],
        a.split[6] * s + b.split[6],
    ];
    p
}

/// A preset's op list holds no `geometry`, `optics`, `retouch`, `local`, `basic.wb_preset` or `basic.wb_pick` (S01 §2.8).
pub fn validate_preset_ops(ops: &[Op]) -> Result<(), EditError> {
    const WHY: &str = "not allowed in a preset";
    for op in ops {
        match op {
            Op::Geometry(_) => return Err(invalid("geometry", WHY)),
            Op::Optics(_) => return Err(invalid("optics", WHY)),
            Op::Retouch(_) => return Err(invalid("retouch", WHY)),
            Op::Local(_) => return Err(invalid("local", WHY)),
            Op::Basic(b) if b.wb_preset.is_some() => {
                return Err(invalid("basic.wb_preset", WHY));
            }
            Op::Basic(b) if b.wb_pick.is_some() => {
                return Err(invalid("basic.wb_pick", WHY));
            }
            _ => {}
        }
    }
    // `EditDoc::validate` lets a photo's own value of an `ADD_0_100` field go below 0; a preset's stays in `range`.
    let doc = EditDoc {
        ops: ops.to_vec(),
        ..Default::default()
    };
    for (path, value) in doc.nums() {
        let (lo, hi) = range(&path);
        if ADD_0_100.contains(&path.as_str()) && !(lo..=hi).contains(&value) {
            return Err(EditError::DocRange {
                path,
                value,
                lo,
                hi,
            });
        }
    }
    Ok(())
}

/// A preset's `normalize` keeps `exposure_target_ev` and `auto_wb`; `subject_lift` is the photo's (S01 §2.8).
pub fn validate_preset_normalize(n: &Normalize) -> Result<(), EditError> {
    if n.subject_lift.is_some() {
        return Err(invalid("normalize.subject_lift", "not allowed in a preset"));
    }
    Ok(())
}

// ---------- the edit panel (S14 §2.11, §3.4) ----------

/// The S10 §2.2 control table as data: the sections in S10 order and the strength slider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Panel {
    pub sections: Vec<PanelSection>,
    /// The document strength; it has no section (S10 §2.2 "outside the groups").
    pub strength: PanelControl,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PanelSection {
    /// `light`, `wb`, `colour`, `detail`, `effects`, `geometry` or `optics`, each a `Group` name; for the tabs of the HSL
    /// control `h`, `s` or `l`.
    pub id: String,
    pub label: String,
    /// In S10 §2.2 order.
    pub controls: Vec<PanelControl>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PanelControl {
    /// The S01 path the control edits, or a composite id such as `curve`.
    pub id: String,
    pub label: String,
    /// Shown before the section's "More".
    pub front: bool,
    pub kind: ControlKind,
    /// The S01 paths this control owns, in order: Reset makes each absent, and a use of any of them counts as a
    /// use of this control. Empty for `auto` (no Reset, no "?").
    pub fields: Vec<String>,
    /// A heading shared with the controls next to it ("Sharpening"), drawn once above them; None for most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<String>,
    /// The name shown where the heading or tab above says the rest ("Amount", "Red"); `label` stays the full name for
    /// VoiceOver, tooltips and help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub short: Option<String>,
    /// The colours of a slider's track as sRGB, evenly spaced from its low end to its high end: what the slider does,
    /// not what it makes of this photo. None for a plain track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub track: Option<Vec<[u8; 3]>>,
}

/// One value of a choice control and its visible name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ChoiceOption {
    /// The value written to the document (serde name).
    pub value: String,
    pub label: String,
}

impl WbPreset {
    /// In panel order (S10 §2.2); the options of the white-balance choice.
    pub const ALL: [WbPreset; 7] = [
        Self::AsShot,
        Self::Daylight,
        Self::Cloudy,
        Self::Shade,
        Self::Tungsten,
        Self::Fluorescent,
        Self::Flash,
    ];

    /// The visible name of the preset.
    pub fn label(self) -> &'static str {
        match self {
            Self::AsShot => "As shot",
            Self::Daylight => "Daylight",
            Self::Cloudy => "Cloudy",
            Self::Shade => "Shade",
            Self::Tungsten => "Tungsten",
            Self::Fluorescent => "Fluorescent",
            Self::Flash => "Flash",
        }
    }
}

/// The colour-grading fields in panel order, which is also the order of `Params::split`, with their labels.
const SPLIT_FIELDS: [(&str, &str); 7] = [
    ("shadow_hue", "Shadow hue"),
    ("shadow_sat", "Shadow strength"),
    ("midtone_hue", "Midtone hue"),
    ("midtone_sat", "Midtone strength"),
    ("highlight_hue", "Highlight hue"),
    ("highlight_sat", "Highlight strength"),
    ("balance", "Balance"),
];

/// The colours the HSL sliders are named after, in degrees and in `look::HUES` order: `HUE_CENTRES` in `render.rs`.
const HUE_DEGREES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0];

/// An HSV colour as sRGB bytes: `h` in degrees, `s` and `v` 0..1.
fn track_colour(h: f32, s: f32, v: f32) -> [u8; 3] {
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + h.rem_euclid(360.0) / 60.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

/// The track of the slider at `path` (`PanelControl::track`). Mid tones only, so a track stands out from a light and
/// from a dark panel, and the ends match what the render does: temperature warms and tint goes magenta to the right,
/// an HSL hue moves 30 degrees either way.
fn track_of(path: &str) -> Option<Vec<[u8; 3]>> {
    let grey = track_colour(0.0, 0.0, 0.6);
    // Once round the colour wheel, with the saturation of each of the seven stops.
    let wheel = |s: fn(u8) -> f32| {
        let stop = |i: u8| track_colour(f32::from(i) * 60.0, s(i), 0.6 + 0.3 * s(i));
        (0..=6).map(stop).collect()
    };
    Some(match path {
        "basic.temp" => vec![
            track_colour(215.0, 0.7, 0.85),
            grey,
            track_colour(40.0, 0.75, 0.9),
        ],
        "basic.tint" => vec![
            track_colour(120.0, 0.6, 0.7),
            grey,
            track_colour(300.0, 0.6, 0.85),
        ],
        "basic.vibrance" | "basic.saturation" => wheel(|i| f32::from(i) / 6.0 * 0.8),
        "basic.split_tone.shadow_hue"
        | "basic.split_tone.midtone_hue"
        | "basic.split_tone.highlight_hue" => wheel(|_| 0.65),
        _ => {
            let (hue, ch) = path.strip_prefix("basic.hsl.")?.split_once('.')?;
            let at = v1::HUES.iter().position(|h| *h == hue)?;
            let h = *HUE_DEGREES.get(at)?;
            match ch {
                "h" => [-30.0, 0.0, 30.0]
                    .map(|d| track_colour(h + d, 0.7, 0.85))
                    .to_vec(),
                "s" => vec![
                    track_colour(h, 0.0, 0.6),
                    track_colour(h, 0.45, 0.72),
                    track_colour(h, 0.9, 0.85),
                ],
                _ => vec![
                    track_colour(h, 0.7, 0.4),
                    track_colour(h, 0.7, 0.7),
                    track_colour(h, 0.45, 0.95),
                ],
            }
        }
    })
}

/// What a control is. HSL and colour grading carry their child sliders; the other composites carry no data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ControlKind {
    /// `(lo, hi)` is the validator's range for the id; a `null` default means the field is absent.
    Slider {
        lo: f64,
        hi: f64,
        step: f64,
        default: Option<f64>,
    },
    Switch {
        default: bool,
    },
    Choice {
        default: String,
        options: Vec<ChoiceOption>,
    },
    Curve,
    /// Tabs `h` (Hue), `s` (Saturation), `l` (Luminance): the `HslTab` serde names; one slider per `look::HUES`.
    Hsl {
        tabs: Vec<PanelSection>,
    },
    /// The colour-grading sliders in panel order. `group` names the tones a slider colours; Balance, for all, has none.
    SplitTone {
        controls: Vec<PanelControl>,
    },
    Crop,
    Rotate,
    WbPicker,
    Auto,
    /// The retouch tool owns the spots; the panel list does not show it.
    Retouch,
}

/// The edit panel (S14 §2.11): ranges from `range`, steps from S10 §2.2, defaults from S01 §3.2.
pub fn panel() -> Panel {
    let c =
        |id: &str, label: &str, front: bool, kind: ControlKind, fields: Vec<String>| PanelControl {
            id: id.to_string(),
            label: label.to_string(),
            front,
            kind,
            fields,
            group: None,
            short: None,
            track: track_of(id),
        };
    // A composite that owns just its own id.
    let own = |id: &str, label: &str, front: bool, kind: ControlKind| {
        c(id, label, front, kind, vec![id.to_string()])
    };
    let slider = |id: &str, label: &str, front: bool, step: f64, default: Option<f64>| {
        let (lo, hi) = range(id);
        own(
            id,
            label,
            front,
            ControlKind::Slider {
                lo,
                hi,
                step,
                default,
            },
        )
    };
    let switch = |id: &str, label: &str, default: bool| {
        own(id, label, false, ControlKind::Switch { default })
    };
    let section = |id: &str, label: &str, controls: Vec<PanelControl>| PanelSection {
        id: id.to_string(),
        label: label.to_string(),
        controls,
    };
    // The serde name of each preset, so the options are exactly what the document accepts.
    let wb_options = WbPreset::ALL
        .iter()
        .filter_map(|w| match serde_json::to_value(w) {
            Ok(Value::String(value)) => Some(ChoiceOption {
                value,
                label: w.label().to_string(),
            }),
            _ => None,
        })
        .collect();
    let zero = Some(0.0);
    let hsl_tabs: Vec<PanelSection> = [("h", "Hue"), ("s", "Saturation"), ("l", "Luminance")]
        .into_iter()
        .map(|(t, tab_label)| {
            let controls = v1::HUES
                .iter()
                .map(|hue| {
                    let mut name = hue.chars();
                    let cap: String = name
                        .next()
                        .map(|f| f.to_uppercase().chain(name).collect())
                        .unwrap_or_default();
                    let mut c = slider(
                        &format!("basic.hsl.{hue}.{t}"),
                        &format!("{cap} {}", tab_label.to_lowercase()),
                        false,
                        1.0,
                        zero,
                    );
                    c.short = Some(cap);
                    c
                })
                .collect();
            section(t, tab_label, controls)
        })
        .collect();
    // Hue-major, then h, s, l.
    let hsl_fields = v1::HUES
        .iter()
        .flat_map(|hue| ["h", "s", "l"].map(|t| format!("basic.hsl.{hue}.{t}")))
        .collect();
    let split_controls: Vec<PanelControl> = SPLIT_FIELDS
        .iter()
        .map(|(k, label)| {
            let mut c = slider(&format!("basic.split_tone.{k}"), label, false, 1.0, zero);
            let (group, short) = match *k {
                "shadow_hue" => (Some("Shadows"), Some("Hue")),
                "shadow_sat" => (Some("Shadows"), Some("Strength")),
                "midtone_hue" => (Some("Midtones"), Some("Hue")),
                "midtone_sat" => (Some("Midtones"), Some("Strength")),
                "highlight_hue" => (Some("Highlights"), Some("Hue")),
                "highlight_sat" => (Some("Highlights"), Some("Strength")),
                _ => (None, None),
            };
            (c.group, c.short) = (group.map(str::to_string), short.map(str::to_string));
            c
        })
        .collect();
    let split_fields = split_controls.iter().map(|c| c.id.clone()).collect();
    let mut panel = Panel {
        sections: vec![
            section(
                "light",
                "Light",
                vec![
                    c("auto", "Auto", true, ControlKind::Auto, vec![]),
                    slider("basic.exposure_ev", "Exposure", true, 0.05, zero),
                    slider("basic.contrast", "Contrast", true, 1.0, zero),
                    slider("basic.highlights", "Highlights", true, 1.0, zero),
                    slider("basic.shadows", "Shadows", true, 1.0, zero),
                    slider("normalize.subject_lift", "Subject light", true, 0.05, zero),
                    slider("basic.whites", "Whites", false, 1.0, zero),
                    slider("basic.blacks", "Blacks", false, 1.0, zero),
                    slider("basic.skew", "Midtone balance", false, 1.0, zero),
                    c(
                        "curve",
                        "Tone curve",
                        false,
                        ControlKind::Curve,
                        ["luma", "r", "g", "b"]
                            .map(|ch| format!("curve.{ch}"))
                            .to_vec(),
                    ),
                ],
            ),
            section(
                "wb",
                "White balance",
                vec![
                    own(
                        "basic.wb_preset",
                        "White balance",
                        true,
                        ControlKind::Choice {
                            default: "as_shot".to_string(),
                            options: wb_options,
                        },
                    ),
                    c(
                        "wb_picker",
                        "White balance picker",
                        true,
                        ControlKind::WbPicker,
                        vec!["basic.wb_pick".to_string()],
                    ),
                    slider("basic.temp", "Temperature", true, 1.0, zero),
                    slider("basic.tint", "Tint", true, 1.0, zero),
                ],
            ),
            section(
                "colour",
                "Colour",
                vec![
                    slider("basic.vibrance", "Vibrance", true, 1.0, zero),
                    slider("basic.saturation", "Saturation", true, 1.0, zero),
                    c(
                        "basic.hsl",
                        "HSL",
                        false,
                        ControlKind::Hsl { tabs: hsl_tabs },
                        hsl_fields,
                    ),
                    c(
                        "basic.split_tone",
                        "Colour grading",
                        false,
                        ControlKind::SplitTone {
                            controls: split_controls,
                        },
                        split_fields,
                    ),
                    switch("basic.monochrome", "Black and white", false),
                ],
            ),
            section(
                "detail",
                "Detail",
                vec![
                    slider(
                        "detail.sharpen.amount",
                        "Sharpening amount",
                        false,
                        1.0,
                        zero,
                    ),
                    slider(
                        "detail.sharpen.radius",
                        "Sharpening radius",
                        false,
                        0.1,
                        None,
                    ),
                    slider(
                        "detail.sharpen.masking",
                        "Sharpening masking",
                        false,
                        1.0,
                        None,
                    ),
                    slider(
                        "detail.nr.luma",
                        "Noise reduction, luminance",
                        false,
                        1.0,
                        zero,
                    ),
                    slider(
                        "detail.nr.color",
                        "Noise reduction, colour",
                        false,
                        1.0,
                        zero,
                    ),
                    slider(
                        "detail.nr.detail",
                        "Noise reduction, detail",
                        false,
                        1.0,
                        None,
                    ),
                    slider("detail.clarity", "Clarity", false, 1.0, zero),
                    slider("detail.dehaze", "Dehaze", false, 1.0, zero),
                ],
            ),
            section(
                "effects",
                "Effects",
                vec![
                    slider("effects.vignette", "Vignette", false, 1.0, zero),
                    slider("effects.grain.amount", "Grain amount", false, 1.0, zero),
                    slider("effects.grain.size", "Grain size", false, 0.1, None),
                    slider("effects.fade", "Fade", false, 1.0, zero),
                ],
            ),
            section(
                "geometry",
                "Geometry",
                vec![
                    own("geometry.crop", "Crop", true, ControlKind::Crop),
                    own("geometry.rotate", "Rotate", true, ControlKind::Rotate),
                    switch("geometry.flip_h", "Flip horizontal", false),
                    switch("geometry.flip_v", "Flip vertical", false),
                    slider("geometry.straighten", "Straighten", false, 0.1, zero),
                    // Owned by its own tool and reset by `Group::Retouch`, not with this section;
                    // `library::panel` leaves it out of the layout.
                    own("retouch.spots", "Retouch", true, ControlKind::Retouch),
                ],
            ),
            section(
                "optics",
                "Optics",
                vec![
                    switch("optics.distortion", "Distortion correction", true),
                    slider(
                        "optics.distortion_amount",
                        "Manual distortion",
                        false,
                        1.0,
                        zero,
                    ),
                ],
            ),
        ],
        strength: slider("strength", "Strength", false, 0.01, Some(1.0)),
    };
    // Sub-groups (owner 2026-12-14): sliders of one tool under one heading. The section's heading names the preset row.
    for c in panel.sections.iter_mut().flat_map(|s| &mut s.controls) {
        let (group, short) = match c.id.as_str() {
            "basic.wb_preset" => (None, Some("Preset")),
            "detail.sharpen.amount" => (Some("Sharpening"), Some("Amount")),
            "detail.sharpen.radius" => (Some("Sharpening"), Some("Radius")),
            "detail.sharpen.masking" => (Some("Sharpening"), Some("Masking")),
            "detail.nr.luma" => (Some("Noise reduction"), Some("Luma")),
            "detail.nr.color" => (Some("Noise reduction"), Some("Colour")),
            "detail.nr.detail" => (Some("Noise reduction"), Some("Detail")),
            "detail.clarity" | "detail.dehaze" => (Some("Clarity and haze"), None),
            _ => continue,
        };
        (c.group, c.short) = (group.map(str::to_string), short.map(str::to_string));
    }
    panel
}

// ---------- explain: the "?" of a control (S12 §2.1 item 3) ----------

/// The HSL editor's open tab: which of `.h`, `.s`, `.l` the "?" pushes. Serde names equal the panel's HSL tab ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum HslTab {
    #[default]
    H,
    S,
    L,
}

impl HslTab {
    fn field(self) -> &'static str {
        match self {
            Self::H => "h",
            Self::S => "s",
            Self::L => "l",
        }
    }

    fn text_key(self) -> &'static str {
        match self {
            Self::H => "basic.hsl.tab_hue",
            Self::S => "basic.hsl.tab_saturation",
            Self::L => "basic.hsl.tab_luminance",
        }
    }
}

/// What the "?" of one control shows (S12 §2.1 item 3). The documents are never committed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExplainPlan {
    /// The current document with the control at each `push` value (companions set first).
    pub docs: [EditDoc; 2],
    /// A number or string push value as text ("-1.5", "3", "tungsten"), else "Look 1"/"Look 2"; for an `add` or
    /// `replace` control the field's total in that document (over the preset), as text.
    pub captions: [String; 2],
    pub view: crate::preview::ExplainView,
    /// The control's help line, or the open tab's for `basic.hsl`; "" when the text has none.
    pub help: String,
    /// `help.no_change` and `help.updating`, so no front end needs the text file.
    pub no_change: String,
    pub updating: String,
}

/// The explain view of a control that a fitted render shows well.
pub const EXPLAIN_FIT: crate::preview::ExplainView =
    crate::preview::ExplainView::Fit { w: 480, h: 320 };
/// A fitted render skips kernels below 0.3 px, so detail and grain controls are looked at 1:1.
pub const EXPLAIN_CROP: crate::preview::ExplainView =
    crate::preview::ExplainView::Crop1to1 { w: 240, h: 160 };

fn explain_set(d: &mut EditDoc, path: &str, v: &Value) -> Result<(), EditError> {
    d.set_value(path, v.clone())
}

fn explain_pushed(
    base: &EditDoc,
    control: &str,
    v: &Value,
    tab: HslTab,
) -> Result<EditDoc, EditError> {
    let mut d = base.clone();
    match control {
        "basic.hsl" => {
            for hue in crate::look::HUES {
                explain_set(&mut d, &format!("basic.hsl.{hue}.{}", tab.field()), v)?;
            }
        }
        "curve" => explain_set(&mut d, "curve.luma", v)?,
        "wb_picker" => explain_set(&mut d, "basic.wb_pick", v)?,
        "basic.split_tone" => {
            for (k, x) in v.as_object().into_iter().flatten() {
                explain_set(&mut d, &format!("basic.split_tone.{k}"), x)?;
            }
        }
        _ => explain_set(&mut d, control, v)?,
    }
    Ok(d)
}

/// The two documents of control `control` on `doc` (a panel control id or `strength`) with their captions, view and
/// help text. `E_ARG` when the text file gives `control` no two-value `push` (`auto`, an HSL tab key, an HSL or
/// split-tone child, an unknown id).
///
/// A single-field control (`add` or `replace`, S10 §2.2a) is captioned with that field's total in each document,
/// the value the render uses over the preset, and its companion is set only when the companion's total is 0.
pub fn explain_plan(doc: &EditDoc, control: &str, tab: HslTab) -> Result<ExplainPlan, EditError> {
    explain_plan_with(doc, control, tab, &fine_tune)
}

/// `explain_plan` with the fine-tune values read through `tune` (the tests give it a preset as ops).
fn explain_plan_with(
    doc: &EditDoc,
    control: &str,
    tab: HslTab,
    tune: &dyn Fn(&EditDoc) -> Result<FineTune, EditError>,
) -> Result<ExplainPlan, EditError> {
    let no = || EditError::Arg {
        name: control.to_string(),
        why: "has no explain".to_string(),
    };
    let entry = crate::text::entry(control).ok_or_else(no)?;
    let Some([v0, v1]) = entry
        .get("push")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    else {
        return Err(no());
    };
    // The field's fine-tune values in `d` (`shown` is what the render uses), when it is a fine-tune field.
    let field = |d: &EditDoc, path: &str| -> Result<Option<FineField>, EditError> {
        Ok(tune(d)?.fields.into_iter().find(|x| x.path == path))
    };
    // A companion value is set when its total is 0 (stored value absent or 0 with no preset), so the two renders
    // differ; over a preset its own value is `v − offset`, so the total is `v`.
    let mut base = doc.clone();
    for (path, v) in entry
        .get("with")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        match field(doc, path)? {
            Some(f) if f.shown == 0.0 => {
                let own = v.as_f64().map_or_else(
                    || v.clone(),
                    |n| serde_json::json!((n - f.offset).max(f.own_lo).min(f.own_hi)),
                );
                explain_set(&mut base, path, &own)?;
            }
            Some(_) => {}
            None if doc.get_value(path).is_none_or(|h| h.as_f64() == Some(0.0)) => {
                explain_set(&mut base, path, v)?;
            }
            None => {}
        }
    }
    let single = matches!(blend_of(control), Some(Blend::Add | Blend::Replace));
    let caption = |d: &EditDoc, v: &Value, i: usize| -> Result<String, EditError> {
        let total = match v {
            // The totals are f32 values: round them, and `+ 0.0` turns -0 into 0.
            Value::Number(_) if single => {
                field(d, control)?.map(|f| (round4(f.shown) + 0.0).to_string())
            }
            _ => None,
        };
        Ok(total.unwrap_or_else(|| match v {
            Value::Number(n) => n.as_f64().map_or_else(|| v.to_string(), |f| f.to_string()),
            Value::String(s) => s.clone(),
            _ => format!("Look {}", i + 1),
        }))
    };
    let help_key = if control == "basic.hsl" {
        tab.text_key()
    } else {
        control
    };
    let msg = |k: &str| crate::text::text(k).unwrap_or_default().to_string();
    let docs = [
        explain_pushed(&base, control, v0, tab)?,
        explain_pushed(&base, control, v1, tab)?,
    ];
    let captions = [caption(&docs[0], v0, 0)?, caption(&docs[1], v1, 1)?];
    Ok(ExplainPlan {
        docs,
        captions,
        view: if control.starts_with("detail.") || control.starts_with("effects.grain.") {
            EXPLAIN_CROP
        } else {
            EXPLAIN_FIT
        },
        help: crate::text::help_line(help_key).unwrap_or_default(),
        no_change: msg("help.no_change"),
        updating: msg("help.updating"),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod explain_tests {
    use super::*;

    fn num(d: &EditDoc, path: &str) -> Option<f64> {
        d.get_value(path).and_then(|v| v.as_f64())
    }

    #[test]
    fn s12_a13_explain_exposure() {
        let p = explain_plan(&EditDoc::default(), "basic.exposure_ev", HslTab::H).unwrap();
        assert_eq!(p.view, EXPLAIN_FIT);
        assert_eq!(num(&p.docs[0], "basic.exposure_ev"), Some(-1.5));
        assert_eq!(num(&p.docs[1], "basic.exposure_ev"), Some(1.5));
        assert_eq!(p.captions, ["-1.5", "1.5"]);
        assert_eq!(p.help, crate::text::help_line("basic.exposure_ev").unwrap());
        assert_eq!(p.no_change, "No visible change on this photo.");
        assert_eq!(p.updating, "Updating…");
    }

    #[test]
    fn s12_a14_explain_companions() {
        let d = EditDoc::default();
        let p = explain_plan(&d, "detail.sharpen.radius", HslTab::H).unwrap();
        assert_eq!(p.view, EXPLAIN_CROP);
        for (i, r) in [0.5, 3.0].into_iter().enumerate() {
            assert_eq!(num(&p.docs[i], "detail.sharpen.amount"), Some(80.0));
            assert_eq!(num(&p.docs[i], "detail.sharpen.radius"), Some(r));
        }
        assert_eq!(p.captions, ["0.5", "3"]);
        let mut d20 = EditDoc::default();
        d20.set_value("detail.sharpen.amount", json!(20)).unwrap();
        let p = explain_plan(&d20, "detail.sharpen.radius", HslTab::H).unwrap();
        assert_eq!(num(&p.docs[0], "detail.sharpen.amount"), Some(20.0));
        let mut d0 = EditDoc::default();
        d0.set_value("detail.sharpen.amount", json!(0)).unwrap();
        let p = explain_plan(&d0, "detail.sharpen.radius", HslTab::H).unwrap();
        assert_eq!(num(&p.docs[0], "detail.sharpen.amount"), Some(80.0));
        let p = explain_plan(&d, "effects.grain.size", HslTab::H).unwrap();
        assert_eq!(p.view, EXPLAIN_CROP);
        for (i, s) in [0.5, 4.0].into_iter().enumerate() {
            assert_eq!(num(&p.docs[i], "effects.grain.amount"), Some(60.0));
            assert_eq!(num(&p.docs[i], "effects.grain.size"), Some(s));
        }
    }

    #[test]
    fn s12_a15_explain_special_rows() {
        let d = EditDoc::default();
        let p = explain_plan(&d, "wb_picker", HslTab::H).unwrap();
        assert_eq!(
            p.docs[0].get_value("basic.wb_pick"),
            Some(json!([0.8, 1.25]))
        );
        assert_eq!(
            p.docs[1].get_value("basic.wb_pick"),
            Some(json!([1.25, 0.8]))
        );
        assert_eq!(p.captions, ["Look 1", "Look 2"]);

        let p = explain_plan(&d, "basic.hsl", HslTab::S).unwrap();
        for hue in crate::look::HUES {
            assert_eq!(num(&p.docs[0], &format!("basic.hsl.{hue}.s")), Some(-60.0));
            assert_eq!(num(&p.docs[1], &format!("basic.hsl.{hue}.s")), Some(60.0));
            assert_eq!(p.docs[0].get_value(&format!("basic.hsl.{hue}.h")), None);
        }
        assert_eq!(
            p.help,
            crate::text::help_line("basic.hsl.tab_saturation").unwrap()
        );

        let p = explain_plan(&d, "curve", HslTab::H).unwrap();
        assert_eq!(
            p.docs[0].get_value("curve.luma"),
            Some(json!([[0.0, 0.0], [0.25, 0.32], [0.75, 0.68], [1.0, 1.0]]))
        );

        let mut sp = EditDoc::default();
        sp.set_value("basic.split_tone.balance", json!(30)).unwrap();
        let p = explain_plan(&sp, "basic.split_tone", HslTab::H).unwrap();
        assert_eq!(num(&p.docs[0], "basic.split_tone.shadow_hue"), Some(220.0));
        assert_eq!(
            num(&p.docs[0], "basic.split_tone.highlight_hue"),
            Some(40.0)
        );
        assert_eq!(num(&p.docs[0], "basic.split_tone.balance"), Some(30.0));

        let p = explain_plan(&d, "basic.monochrome", HslTab::H).unwrap();
        assert_eq!(p.captions, ["Look 1", "Look 2"]);
        let p = explain_plan(&d, "basic.wb_preset", HslTab::H).unwrap();
        assert_eq!(p.captions, ["tungsten", "shade"]);
    }

    /// Over a preset the labels are the totals of the pushed documents, and a companion the preset already sets is
    /// left alone.
    #[test]
    fn s12_a13_explain_labels_are_totals_over_a_preset() {
        let preset: Vec<Op> = serde_json::from_value(json!([
            { "basic": { "contrast": 30 } },
            { "detail": { "sharpen": { "amount": 60 } } }
        ]))
        .unwrap();
        let norm = crate::preset::Normalize::default();
        let tune = |d: &EditDoc| Ok(fine_tune_ops(&preset, &norm, 0.0, d));
        let mut d = EditDoc::default();
        d.set_value("strength", json!(0.5)).unwrap();
        d.set_value("basic.contrast", json!(10)).unwrap();
        let p = explain_plan_with(&d, "basic.contrast", HslTab::H, &tune).unwrap();
        for (doc, v) in p.docs.iter().zip([-60.0, 60.0]) {
            assert_eq!(num(doc, "basic.contrast"), Some(v));
        }
        // 30 × 0.5 + (−60) and 30 × 0.5 + 60
        assert_eq!(p.captions, ["-45", "75"]);
        // No own value, only the preset's 30 × 0.5.
        let mut d = EditDoc::default();
        d.set_value("strength", json!(0.5)).unwrap();
        let p = explain_plan_with(&d, "basic.contrast", HslTab::H, &tune).unwrap();
        assert_eq!(p.captions, ["-45", "75"]);
        // The preset's sharpen amount 60 × 0.5 is not 0, so the companion is not forced to 80.
        let p = explain_plan_with(&d, "detail.sharpen.radius", HslTab::H, &tune).unwrap();
        assert_eq!(num(&p.docs[0], "detail.sharpen.amount"), None);
        assert_eq!(p.captions, ["0.5", "3"]);
        // A negative own that cancels the preset's value to 0 does get the companion: own 80 − 30, so the total is 80.
        d.set_value("detail.sharpen.amount", json!(-30)).unwrap();
        let p = explain_plan_with(&d, "detail.sharpen.radius", HslTab::H, &tune).unwrap();
        assert_eq!(num(&p.docs[0], "detail.sharpen.amount"), Some(50.0));
        let amount = |d: &EditDoc| resolve_ops(&preset, &norm, 0.0, d).sharpen_amount;
        assert_eq!(amount(&p.docs[0]), 80.0);
    }

    #[test]
    fn s12_a13_explain_auto_and_unknown() {
        for id in ["auto", "nope", "basic.hsl.tab_hue", "basic.hsl.red.h"] {
            assert!(
                matches!(
                    explain_plan(&EditDoc::default(), id, HslTab::H),
                    Err(EditError::Arg { .. })
                ),
                "{id}"
            );
        }
    }

    #[test]
    fn s12_a1_every_panel_control_explains() {
        let p = panel();
        let ids = p
            .sections
            .iter()
            .flat_map(|s| &s.controls)
            .filter(|c| !matches!(c.kind, ControlKind::Auto | ControlKind::Retouch))
            .chain([&p.strength])
            .map(|c| c.id.as_str());
        for id in ids {
            let plan = explain_plan(&EditDoc::default(), id, HslTab::H).unwrap_or_else(|e| {
                panic!("{id}: {e:?}");
            });
            assert_ne!(plan.docs[0], plan.docs[1], "{id}");
            assert!(
                !plan.no_change.is_empty() && !plan.updating.is_empty(),
                "{id}: help texts missing"
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod panel_tests {
    use super::*;

    /// S14-A14: the panel agrees with the validator, its defaults are accepted, its sections are in
    /// S10 order, and it equals the committed fixture.
    #[test]
    fn s14_a14_panel_matches_validator() {
        let p = panel();
        let ids: Vec<&str> = p.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            ["light", "wb", "colour", "detail", "effects", "geometry", "optics"]
        );

        // A control and the children of HSL and colour grading.
        fn walk(c: &PanelControl) -> Vec<&PanelControl> {
            let mut out = vec![c];
            match &c.kind {
                ControlKind::Hsl { tabs } => {
                    out.extend(tabs.iter().flat_map(|t| &t.controls));
                }
                ControlKind::SplitTone { controls } => out.extend(controls),
                _ => {}
            }
            out
        }
        let all: Vec<&PanelControl> = p
            .sections
            .iter()
            .flat_map(|s| &s.controls)
            .chain([&p.strength])
            .flat_map(walk)
            .collect();
        let mut seen = std::collections::HashSet::new();
        for c in &all {
            assert!(seen.insert(c.id.as_str()), "{}: duplicate id", c.id);
            // The value of the default in the S14 §2.11 item 7 form; `None` for composites and null.
            let default = match &c.kind {
                ControlKind::Slider {
                    lo,
                    hi,
                    step,
                    default,
                } => {
                    assert_eq!((*lo, *hi), range(&c.id), "{}: range", c.id);
                    assert!(*step > 0.0, "{}: step", c.id);
                    default.map(|d| {
                        assert!((*lo..=*hi).contains(&d), "{}: default {d} outside", c.id);
                        format!("{d}")
                    })
                }
                ControlKind::Switch { default } => Some(format!("{default}")),
                ControlKind::Choice { default, options } => {
                    assert!(
                        options.iter().any(|o| o.value == *default),
                        "{}: default not an option",
                        c.id
                    );
                    for o in options {
                        EditDoc::default()
                            .set(&c.id, &o.value)
                            .unwrap_or_else(|e| panic!("{}={}: {e:?}", c.id, o.value));
                    }
                    Some(default.clone())
                }
                _ => None,
            };
            if let Some(v) = default {
                EditDoc::default()
                    .set(&c.id, &v)
                    .unwrap_or_else(|e| panic!("{}={v}: {e:?}", c.id));
            }
        }
        let wb = all.iter().find(|c| c.id == "basic.wb_preset").unwrap();
        let ControlKind::Choice { options, .. } = &wb.kind else {
            panic!("basic.wb_preset is not a choice");
        };
        assert_eq!(options.len(), 7, "every WbPreset is an option");
        for o in options {
            serde_json::from_value::<WbPreset>(json!(o.value)).unwrap();
        }

        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/panel.json");
        if std::env::var_os("RAWFLOW_BLESS").is_some() {
            let mut text = serde_json::to_string_pretty(&p).unwrap();
            text.push('\n');
            std::fs::write(path, text).unwrap();
        }
        let text = std::fs::read_to_string(path).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), fixture, "panel.json");
        assert_eq!(serde_json::from_value::<Panel>(fixture).unwrap(), p);
    }

    fn top_level(p: &Panel) -> Vec<&PanelControl> {
        p.sections
            .iter()
            .flat_map(|s| &s.controls)
            .chain([&p.strength])
            .collect()
    }

    fn fields_of<'a>(p: &'a Panel, id: &str) -> Vec<&'a str> {
        let c = top_level(p).into_iter().find(|c| c.id == id).unwrap();
        c.fields.iter().map(String::as_str).collect()
    }

    #[test]
    fn s10_a60_panel_fields_match_tauri() {
        let p = panel();
        assert!(fields_of(&p, "auto").is_empty());
        let hsl = fields_of(&p, "basic.hsl");
        assert_eq!(hsl.len(), 24);
        assert_eq!(hsl[0], "basic.hsl.red.h");
        assert_eq!(hsl[1], "basic.hsl.red.s");
        assert_eq!(hsl[23], "basic.hsl.magenta.l");
        assert_eq!(
            fields_of(&p, "basic.split_tone"),
            [
                "basic.split_tone.shadow_hue",
                "basic.split_tone.shadow_sat",
                "basic.split_tone.midtone_hue",
                "basic.split_tone.midtone_sat",
                "basic.split_tone.highlight_hue",
                "basic.split_tone.highlight_sat",
                "basic.split_tone.balance",
            ]
        );
        assert_eq!(
            fields_of(&p, "curve"),
            ["curve.luma", "curve.r", "curve.g", "curve.b"]
        );
        assert_eq!(fields_of(&p, "wb_picker"), ["basic.wb_pick"]);
        for id in [
            "geometry.crop",
            "geometry.rotate",
            "basic.exposure_ev",
            "strength",
        ] {
            assert_eq!(fields_of(&p, id), [id]);
        }
        for c in top_level(&p) {
            let kids: Vec<&PanelControl> = match &c.kind {
                ControlKind::Hsl { tabs } => tabs.iter().flat_map(|t| &t.controls).collect(),
                ControlKind::SplitTone { controls } => controls.iter().collect(),
                _ => vec![],
            };
            for k in kids {
                assert_eq!(k.fields, std::slice::from_ref(&k.id), "{}", k.id);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for c in top_level(&p) {
            for f in &c.fields {
                assert!(seen.insert(f.as_str()), "{f} is owned twice");
            }
        }
    }

    /// The `ops` of the mac fixtures' full document (crates/api/tests/mac_fixtures.rs `FULL_DOC`).
    const FULL_OPS: &str = r#"{"v":2,"normalize":{"subject_lift":0.2},"ops":[
{"basic":{"exposure_ev":0.5,"contrast":10,"highlights":-20,"shadows":15,"whites":5,"blacks":-5,"skew":3,
"temp":12,"tint":-4,"vibrance":8,"saturation":-6,"wb_preset":"cloudy","wb_pick":[0.4,0.6],"monochrome":true,
"hsl":{"red":{"h":5,"s":-10,"l":2},"orange":{"h":-3,"s":4,"l":1},"yellow":{"h":1,"s":2,"l":3},
"green":{"h":-8,"s":-20,"l":0},"aqua":{"h":2,"s":0,"l":-4},"blue":{"h":-5,"s":12,"l":-6},
"purple":{"h":0,"s":3,"l":5},"magenta":{"h":4,"s":-2,"l":1}},
"split_tone":{"balance":10,"highlight_hue":40,"highlight_sat":20,"midtone_hue":120,"midtone_sat":10,"shadow_hue":220,"shadow_sat":15}}},
{"curve":{"luma":[[0,0],[0.5,0.55],[1,1]],"r":[[0,0],[1,0.95]],"g":[[0,0.02],[1,1]],"b":[[0,0],[1,1]]}},
{"detail":{"clarity":12,"dehaze":30,"nr":{"luma":20,"color":25,"detail":60},"sharpen":{"amount":40,"radius":1.2,"masking":30}}},
{"effects":{"fade":10,"vignette":-20,"grain":{"amount":15,"size":1.5}}},
{"optics":{"distortion":false,"distortion_amount":-12}},
{"geometry":{"crop":[0.1,0.1,0.8,0.8],"flip_h":true,"flip_v":false,"rotate":90,"straighten":2.5}},
{"retouch":{"spots":[{"kind":"heal","x":0.5,"y":0.4,"r":0.01,"feather":0.5,"sx":0.6,"sy":0.4}]}}
]}"#;

    fn leaves(prefix: &str, v: &Value, out: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let p = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    leaves(&p, x, out);
                }
            }
            _ => {
                out.insert(prefix.to_string());
            }
        }
    }

    #[test]
    fn s10_a60_panel_fields_cover_the_doc_and_reset_with_their_group() {
        let p = panel();
        let full: EditDoc = serde_json::from_str(FULL_OPS).unwrap();
        for (section, g) in [
            ("light", Group::Light),
            ("wb", Group::Wb),
            ("colour", Group::Colour),
            ("detail", Group::Detail),
            ("effects", Group::Effects),
            ("geometry", Group::Geometry),
            ("optics", Group::Optics),
        ] {
            let s = p.sections.iter().find(|s| s.id == section).unwrap();
            let reset = reset_section(&full, g);
            for f in s.controls.iter().flat_map(|c| &c.fields) {
                assert!(full.get_value(f).is_some(), "{f}: absent in the full doc");
                if f == "retouch.spots" {
                    // The spots have their own tool and group: a section reset keeps them.
                    assert!(reset.get_value(f).is_some(), "{f}: gone by {section}");
                    assert!(reset_group(&full, Group::Retouch).get_value(f).is_none());
                    continue;
                }
                assert!(
                    reset.get_value(f).is_none(),
                    "{f}: kept by reset of {section}"
                );
            }
        }
        let owned: std::collections::BTreeSet<String> = p
            .sections
            .iter()
            .flat_map(|s| &s.controls)
            .flat_map(|c| c.fields.clone())
            .collect();
        let mut doc_leaves = std::collections::BTreeSet::new();
        let root = serde_json::to_value(&full).unwrap();
        for op in root["ops"].as_array().unwrap() {
            leaves("", op, &mut doc_leaves);
        }
        leaves("normalize", &root["normalize"], &mut doc_leaves);
        assert_eq!(owned, doc_leaves);
    }

    /// S10-A69: an edited section is one whose Reset would change the photo: sliders, a curve and photo-only values; a
    /// stored default is not an edit, and neither is what the preset sets or Auto's `auto_wb`.
    #[test]
    fn s10_a69_edited_sections() {
        let of = |ops: Value, normalize: Value| {
            let d =
                json!({ "v": 2, "preset": "moody-dark@1.0.0", "ops": ops, "normalize": normalize });
            let d: EditDoc = serde_json::from_value(d).unwrap();
            assert_eq!(fine_tune(&d).unwrap().edited, edited_sections(&d));
            edited_sections(&d)
        };
        let none: [&str; 0] = [];
        assert_eq!(of(json!([]), json!({})), none);
        let defaults = json!([
            { "basic": { "contrast": 0, "wb_preset": "as_shot", "monochrome": false } },
            { "curve": { "r": [[0, 0], [1, 1]] } },
            { "optics": { "distortion": true } }
        ]);
        assert_eq!(of(defaults, json!({ "subject_lift": 0 })), none);
        for (op, want) in [
            (json!({ "basic": { "contrast": 1 } }), "light"),
            (json!({ "curve": { "b": [[0, 0.1], [1, 1]] } }), "light"),
            (json!({ "basic": { "wb_pick": [1.2, 0.9] } }), "wb"),
            (json!({ "basic": { "wb_preset": "shade" } }), "wb"),
            (
                json!({ "basic": { "hsl": { "red": { "l": 3 } } } }),
                "colour",
            ),
            (
                json!({ "detail": { "sharpen": { "radius": 1.0 } } }),
                "detail",
            ),
            (json!({ "effects": { "fade": -5 } }), "effects"),
            (json!({ "optics": { "distortion": false } }), "optics"),
        ] {
            assert_eq!(of(json!([op]), json!({})), [want], "{op}");
        }
        assert_eq!(of(json!([]), json!({ "subject_lift": 0.2 })), ["light"]);
        // Auto's, and no control shows it
        assert_eq!(of(json!([]), json!({ "auto_wb": "off" })), none);
        assert_eq!(of(json!([]), json!({ "exposure_target_ev": 1.0 })), none);
        let full: EditDoc = serde_json::from_str(FULL_OPS).unwrap();
        assert_eq!(edited_sections(&full).len(), panel().sections.len());
    }

    /// S10-A70: which sliders have colour stops, and that the ends go the way the render does.
    #[test]
    fn s10_a70_tracks() {
        let p = panel();
        let mut with = Vec::new();
        for c in top_level(&p) {
            let kids: Vec<&PanelControl> = match &c.kind {
                ControlKind::Hsl { tabs } => tabs.iter().flat_map(|t| &t.controls).collect(),
                ControlKind::SplitTone { controls } => controls.iter().collect(),
                _ => vec![c],
            };
            with.extend(kids.into_iter().filter(|c| c.track.is_some()));
        }
        assert_eq!(with.len(), 4 + 24 + 3);
        assert!(with.iter().all(|c| c.track.as_ref().unwrap().len() >= 3));
        let ends = |id: &str| {
            let t = with.iter().find(|c| c.id == id).unwrap().track.clone();
            let t = t.unwrap();
            (t[0], t[t.len() - 1])
        };
        let is_grey = |[r, g, b]: [u8; 3]| r == g && g == b;
        // Temperature: blue to amber. Tint: green to magenta. Both grey in the middle, at 0.
        let (cool, warm) = ends("basic.temp");
        assert!(cool[2] > cool[0] && warm[0] > warm[2]);
        let (green, magenta) = ends("basic.tint");
        assert!(green[1] > green[0] && magenta[0] > magenta[1] && magenta[2] > magenta[1]);
        for id in ["basic.vibrance", "basic.saturation", "basic.hsl.blue.s"] {
            let (lo, hi) = ends(id);
            assert!(is_grey(lo) && !is_grey(hi), "{id}");
        }
        // Red hue: 30 degrees either way, so pink to orange.
        let (pink, orange) = ends("basic.hsl.red.h");
        assert!(pink[2] > pink[1] && orange[1] > orange[2]);
        let (dark, light) = ends("basic.hsl.green.l");
        assert!(dark[1] < light[1]);
        let (lo, hi) = ends("basic.split_tone.shadow_hue");
        assert_eq!(lo, hi, "the wheel closes");
    }

    #[test]
    fn s10_a60_wb_choice_labels() {
        assert_eq!(
            WbPreset::ALL.map(WbPreset::label),
            [
                "As shot",
                "Daylight",
                "Cloudy",
                "Shade",
                "Tungsten",
                "Fluorescent",
                "Flash"
            ]
        );
        let p = panel();
        let wb = top_level(&p)
            .into_iter()
            .find(|c| c.id == "basic.wb_preset")
            .unwrap();
        let ControlKind::Choice { options, .. } = &wb.kind else {
            panic!("not a choice");
        };
        let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(
            values,
            [
                "as_shot",
                "daylight",
                "cloudy",
                "shade",
                "tungsten",
                "fluorescent",
                "flash"
            ]
        );
        for o in options {
            let w: WbPreset = serde_json::from_value(json!(o.value)).unwrap();
            assert_eq!(o.label, w.label());
        }
    }

    #[test]
    fn s10_a60_hsl_and_split_tone_children() {
        let p = panel();
        let find = |id: &str| {
            top_level(&p)
                .into_iter()
                .find(|c| c.id == id)
                .unwrap()
                .kind
                .clone()
        };
        let ControlKind::Hsl { tabs } = find("basic.hsl") else {
            panic!("not hsl");
        };
        let ids: Vec<&str> = tabs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["h", "s", "l"]);
        let parsed: Vec<HslTab> = ids
            .iter()
            .map(|id| serde_json::from_value(json!(id)).unwrap())
            .collect();
        assert_eq!(parsed, [HslTab::H, HslTab::S, HslTab::L]);
        let labels: Vec<&str> = tabs.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Hue", "Saturation", "Luminance"]);
        assert!(tabs.iter().all(|t| t.controls.len() == 8));
        let pair = |t: usize, i: usize| {
            let c = &tabs[t].controls[i];
            (c.id.as_str(), c.label.as_str())
        };
        assert_eq!(pair(0, 0), ("basic.hsl.red.h", "Red hue"));
        assert_eq!(pair(1, 1), ("basic.hsl.orange.s", "Orange saturation"));
        assert_eq!(pair(2, 7), ("basic.hsl.magenta.l", "Magenta luminance"));
        for t in &tabs {
            let short: Vec<_> = t
                .controls
                .iter()
                .filter_map(|c| c.short.as_deref())
                .collect();
            let names = "Red Orange Yellow Green Aqua Blue Purple Magenta";
            assert_eq!(short.join(" "), names);
        }
        for c in tabs.iter().flat_map(|t| &t.controls) {
            assert_eq!(
                c.kind,
                ControlKind::Slider {
                    lo: -100.0,
                    hi: 100.0,
                    step: 1.0,
                    default: Some(0.0)
                },
                "{}",
                c.id
            );
        }
        let ControlKind::SplitTone { controls } = find("basic.split_tone") else {
            panic!("not split tone");
        };
        let got: Vec<(&str, &str, f64, f64)> = controls
            .iter()
            .map(|c| {
                let ControlKind::Slider {
                    lo,
                    hi,
                    step,
                    default,
                } = c.kind
                else {
                    panic!("{}: not a slider", c.id);
                };
                assert_eq!((step, default), (1.0, Some(0.0)), "{}", c.id);
                (c.id.as_str(), c.label.as_str(), lo, hi)
            })
            .collect();
        assert_eq!(
            got,
            [
                ("basic.split_tone.shadow_hue", "Shadow hue", 0.0, 360.0),
                ("basic.split_tone.shadow_sat", "Shadow strength", 0.0, 100.0),
                ("basic.split_tone.midtone_hue", "Midtone hue", 0.0, 360.0),
                (
                    "basic.split_tone.midtone_sat",
                    "Midtone strength",
                    0.0,
                    100.0
                ),
                (
                    "basic.split_tone.highlight_hue",
                    "Highlight hue",
                    0.0,
                    360.0
                ),
                (
                    "basic.split_tone.highlight_sat",
                    "Highlight strength",
                    0.0,
                    100.0
                ),
                ("basic.split_tone.balance", "Balance", -100.0, 100.0),
            ]
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod value_tests {
    use super::*;

    #[test]
    fn set_value_round_trip() {
        let mut d = EditDoc::default();
        d.set_value("basic.split_tone.balance", json!(30)).unwrap();
        assert_eq!(
            d.get_value("basic.split_tone.balance")
                .and_then(|v| v.as_f64()),
            Some(30.0)
        );
        assert_eq!(EditDoc::default().get_value("detail.sharpen.amount"), None);
        let before = d.clone();
        let err = d.set_value("basic.exposure_ev", json!(9.0)).unwrap_err();
        assert!(matches!(err, EditError::DocRange { .. }), "{err:?}");
        assert_eq!(d, before);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod own_range_tests {
    use super::*;

    fn fade_ops(v: f64) -> Vec<Op> {
        serde_json::from_value(json!([{ "effects": { "fade": v } }])).unwrap()
    }

    fn fade_of(preset: &[Op], own: Option<f64>) -> f32 {
        let mut d = EditDoc::default();
        if let Some(v) = own {
            d.set_value("effects.fade", json!(v)).unwrap();
        }
        resolve_ops(preset, &crate::preset::Normalize::default(), 0.0, &d).fade
    }

    /// A photo's own 0..100 add-field may go below zero; the total is floored at 0; presets and the panel keep 0..100.
    #[test]
    fn s01_a39_own_value_below_zero_and_the_floor() {
        assert_eq!(fade_of(&fade_ops(40.0), Some(-30.0)), 10.0);
        assert_eq!(fade_of(&[], Some(-30.0)), 0.0);
        assert_eq!(fade_of(&fade_ops(40.0), Some(-100.0)), 0.0);
        // The top is not clamped: totals above 100 render as v1 summed them (grain, split saturation).
        assert_eq!(fade_of(&fade_ops(90.0), Some(30.0)), 120.0);
        let over: Vec<Op> = serde_json::from_value(json!([
            { "effects": { "grain": { "amount": 80 } } },
            { "basic": { "split_tone": { "shadow_sat": 90 } } }
        ]))
        .unwrap();
        let mut d = EditDoc::default();
        d.set_value("effects.grain.amount", json!(50)).unwrap();
        d.set_value("basic.split_tone.shadow_sat", json!(40))
            .unwrap();
        let p = resolve_ops(&over, &crate::preset::Normalize::default(), 0.0, &d);
        assert_eq!((p.grain_amount, p.split[1]), (130.0, 130.0));
        let mut d = EditDoc::default();
        assert!(d.set_value("effects.fade", json!(-100)).is_ok());
        assert!(matches!(
            d.set_value("effects.fade", json!(-101)),
            Err(EditError::DocRange { .. })
        ));
        assert!(matches!(
            validate_preset_ops(&fade_ops(-1.0)),
            Err(EditError::DocRange { lo, hi, .. }) if (lo, hi) == (0.0, 100.0)
        ));
        assert_eq!(validate_preset_ops(&fade_ops(0.0)), Ok(()));
        let fade = panel()
            .sections
            .iter()
            .flat_map(|s| &s.controls)
            .find(|c| c.id == "effects.fade")
            .unwrap()
            .kind
            .clone();
        assert!(matches!(fade, ControlKind::Slider { lo, hi, .. } if (lo, hi) == (0.0, 100.0)));
    }
}
