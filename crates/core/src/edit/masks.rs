// SPDX-License-Identifier: GPL-3.0-or-later
//! Every change of a photo's masks (S05 §2.19) as an edit of the document: the list, the shapes, the brush and the
//! limits. Where a new shape goes on the photo is `preview::Engine::local_new`'s.
use super::local::{shape_nums, MAX_MASKS, MAX_PARTS, MAX_STROKES, MAX_STROKE_POINTS, STROKE_GRID};
use super::{
    put_local, EditDoc, EditError, Local, LocalAdjust, LocalMask, MaskLoop, MaskPart, MaskRange,
    MaskShape, MaskStroke, Op, PartOp,
};
use serde::{Deserialize, Serialize};

/// Masks and parts are named by their place in the list, from 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalOp {
    /// No change: the room left, with `mask` selected.
    Read {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        mask: Option<usize>,
    },
    /// A new mask at the end of the list, as `preview_local_new` makes it.
    AddMask {
        new: LocalMask,
    },
    RemoveMask {
        mask: usize,
    },
    /// The copy comes after the mask and is selected.
    DuplicateMask {
        mask: usize,
    },
    /// One more shape at the end of a mask.
    AddPart {
        mask: usize,
        new: MaskPart,
    },
    /// Not the only shape, and not the one the next shape is cut out of.
    RemovePart {
        mask: usize,
        part: usize,
    },
    /// New places for a gradient or an ellipse, kept within what can be stored.
    SetShape {
        mask: usize,
        part: usize,
        shape: MaskShape,
    },
    /// One pointer stroke; with no `mask` it starts a new one. `erase` takes away from what the mask covers, whatever
    /// its shapes are, and painting gives back what was erased.
    AddStroke {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        mask: Option<usize>,
        /// `LocalPoints.r`: a fraction of the decoded width.
        r: f64,
        soft: f64,
        erase: bool,
        /// `x, y` of `LocalPoints.points`; places off the photo go to its edge.
        pts: Vec<[f64; 2]>,
        /// `LocalPoints.aspect`.
        aspect: f64,
    },
    /// The inside of a line drawn round something, kept as drawn; with no `mask` it starts a new one. `cut` takes it away
    /// from what the mask covers, whatever its shapes are.
    AddLoop {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        mask: Option<usize>,
        cut: bool,
        /// `x, y` of `LocalPoints.points`, in the order drawn; it closes itself. Places off the photo go to its edge.
        pts: Vec<[f64; 2]>,
        /// `LocalPoints.aspect`.
        aspect: f64,
    },
    /// Takes back the newest stroke; a mask that has nothing else goes with it.
    UndoStroke {
        mask: usize,
    },
    /// `slider` = a field of `LocalAdjust`.
    SetSlider {
        mask: usize,
        slider: String,
        value: f64,
    },
    /// Every slider to 0; the area stays.
    ResetSliders {
        mask: usize,
    },
    SetRange {
        mask: usize,
        range: MaskRange,
    },
    SetAmount {
        mask: usize,
        amount: f64,
    },
    SetInvert {
        mask: usize,
        invert: bool,
    },
    SetOff {
        mask: usize,
        off: bool,
    },
    /// Removes every mask.
    Clear,
}

/// How much more fits into this photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalRoom {
    pub masks: usize,
    /// Shapes of the selected mask; 0 with none.
    pub parts: usize,
    /// Brush strokes and lasso loops.
    pub strokes: usize,
    /// Points of both.
    pub points: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalEdit {
    pub doc: EditDoc,
    /// The mask to select now, if any.
    pub mask: Option<usize>,
    /// The shape that was added, changed or painted on.
    pub part: Option<usize>,
    pub room: LocalRoom,
}

fn arg(name: &str, why: impl Into<String>) -> EditError {
    EditError::Arg {
        name: name.to_string(),
        why: why.into(),
    }
}

fn at<'a, T>(name: &str, list: &'a mut [T], i: usize) -> Result<&'a mut T, EditError> {
    let n = list.len();
    list.get_mut(i)
        .ok_or_else(|| arg(name, format!("no {name} {i}; there are {n}")))
}

/// Strokes with loops, and the points of both, of all masks.
fn used(masks: &[LocalMask]) -> (usize, usize) {
    let shapes = masks.iter().flat_map(|m| &m.parts).map(|p| &p.shape);
    shapes.fold((0, 0), |(n, points), s| {
        let (more, values): (usize, usize) = match s {
            MaskShape::Brush { strokes } => {
                (strokes.len(), strokes.iter().map(|s| s.pts.len()).sum())
            }
            MaskShape::Lasso { loops } => (loops.len(), loops.iter().map(|l| l.pts.len()).sum()),
            _ => (0, 0),
        };
        (n + more, points + values / 2)
    })
}

/// `doc` with its masks changed by `op`. An error leaves nothing changed: `E_MASK_LIMIT` when there is no room,
/// `E_ARG` for a mask, shape or slider that is not there, `E_DOC_INVALID` for a value S01 §3.2.1 refuses.
pub fn local_edit(doc: &EditDoc, op: LocalOp) -> Result<LocalEdit, EditError> {
    let mut masks = doc.masks().to_vec();
    let mut part = None;
    let mask = match op {
        LocalOp::Read { mask } => {
            if let Some(i) = mask {
                at("mask", &mut masks, i)?;
            }
            mask
        }
        LocalOp::AddMask { new } => {
            masks.push(new);
            Some(masks.len() - 1)
        }
        LocalOp::RemoveMask { mask } => {
            at("mask", &mut masks, mask)?;
            masks.remove(mask);
            masks.len().checked_sub(1).map(|last| mask.min(last))
        }
        LocalOp::DuplicateMask { mask } => {
            let copy = at("mask", &mut masks, mask)?.clone();
            masks.insert(mask + 1, copy);
            Some(mask + 1)
        }
        LocalOp::AddPart { mask, new } => {
            let parts = &mut at("mask", &mut masks, mask)?.parts;
            parts.push(new);
            part = Some(parts.len() - 1);
            Some(mask)
        }
        LocalOp::RemovePart { mask, part: i } => {
            let parts = &mut at("mask", &mut masks, mask)?.parts;
            at("part", parts, i)?;
            parts.remove(i);
            match parts.first().map(|p| p.op) {
                Some(PartOp::Add) => {}
                Some(PartOp::Subtract) => {
                    let why = "another shape is cut out of this one; remove that one first, or the whole mask";
                    return Err(arg("part", why));
                }
                None => return Err(arg("part", "this is the only shape; remove the mask")),
            }
            Some(mask)
        }
        LocalOp::SetShape {
            mask,
            part: i,
            mut shape,
        } => {
            let old = &mut at("part", &mut at("mask", &mut masks, mask)?.parts, i)?.shape;
            let moves = matches!(shape, MaskShape::Linear { .. } | MaskShape::Radial { .. });
            if !moves || std::mem::discriminant(old) != std::mem::discriminant(&shape) {
                return Err(arg("shape", "not the kind of shape that is there"));
            }
            for (name, v, lo, hi) in shape_nums(&mut shape) {
                if name == "radial.angle" && !(lo..=hi).contains(v) {
                    *v = (*v - lo).rem_euclid(hi - lo) + lo;
                }
                *v = v.clamp(lo, hi);
            }
            *old = shape;
            part = Some(i);
            Some(mask)
        }
        LocalOp::AddStroke {
            mask,
            r,
            soft,
            erase,
            pts,
            aspect,
        } => {
            let r = r.clamp(0.001, 0.25);
            let stroke = MaskStroke {
                r,
                soft: soft.clamp(0.0, 1.0),
                erase,
                pts: simplify(&pts, aspect, r / 8.0)?,
            };
            let i = match mask {
                Some(i) => {
                    part = Some(paint(at("mask", &mut masks, i)?, stroke));
                    i
                }
                None if erase => return Err(arg("mask", "there is nothing to erase yet")),
                None => {
                    part = Some(0);
                    start(&mut masks, brush(PartOp::Add, stroke))
                }
            };
            Some(i)
        }
        LocalOp::AddLoop {
            mask,
            cut,
            pts,
            aspect,
        } => {
            let mut pts = simplify(&pts, aspect, LOOP_TOLERANCE)?;
            // The line closes itself; a drag that ends where it began would store that place twice.
            if pts.len() > 2 && pts.get(..2) == pts.get(pts.len() - 2..) {
                pts.truncate(pts.len() - 2);
            }
            if pts.len() < 6 {
                return Err(arg("pts", "the line goes round nothing"));
            }
            let i = match mask {
                Some(i) => {
                    part = Some(enclose(at("mask", &mut masks, i)?, cut, pts));
                    i
                }
                None if cut => return Err(arg("mask", "there is nothing to cut out of yet")),
                None => {
                    part = Some(0);
                    start(&mut masks, lasso(PartOp::Add, pts))
                }
            };
            Some(i)
        }
        LocalOp::UndoStroke { mask } => {
            let parts = &mut at("mask", &mut masks, mask)?.parts;
            if !unpaint(parts) {
                return Err(arg("mask", "there is no brush stroke to take back"));
            }
            let gone = parts.is_empty();
            if gone {
                masks.remove(mask);
            }
            (!gone).then_some(mask)
        }
        LocalOp::SetSlider {
            mask,
            slider,
            value,
        } => {
            let mut all = at("mask", &mut masks, mask)?.adjust.each();
            match all.iter_mut().find(|(name, _)| *name == slider) {
                Some((_, v)) => **v = value,
                None => {
                    let names: Vec<_> = all.iter().map(|(name, _)| *name).collect();
                    let why = format!("no {slider}; use {}", names.join(", "));
                    return Err(arg("slider", why));
                }
            }
            Some(mask)
        }
        LocalOp::ResetSliders { mask } => {
            at("mask", &mut masks, mask)?.adjust = LocalAdjust::default();
            Some(mask)
        }
        LocalOp::SetRange { mask, range } => {
            at("mask", &mut masks, mask)?.range = range;
            Some(mask)
        }
        LocalOp::SetAmount { mask, amount } => {
            at("mask", &mut masks, mask)?.amount = amount;
            Some(mask)
        }
        LocalOp::SetInvert { mask, invert } => {
            at("mask", &mut masks, mask)?.invert = invert;
            Some(mask)
        }
        LocalOp::SetOff { mask, off } => {
            at("mask", &mut masks, mask)?.off = off;
            Some(mask)
        }
        LocalOp::Clear => {
            masks.clear();
            None
        }
    };
    let (strokes, points) = used(&masks);
    let full = |why| Err(EditError::MaskLimit { why });
    if masks.len() > MAX_MASKS {
        return full("A photo can have 8 masks. Delete one to add another.");
    }
    if masks.iter().any(|m| m.parts.len() > MAX_PARTS) {
        return full("A mask can have 6 shapes. Remove one to add another.");
    }
    if strokes > MAX_STROKES || points > MAX_STROKE_POINTS {
        return full(
            "This photo has no room for more brush strokes and lasso lines. Undo some or delete a mask.",
        );
    }
    let room = LocalRoom {
        masks: MAX_MASKS - masks.len(),
        parts: mask
            .and_then(|i| masks.get(i))
            .map_or(0, |m| MAX_PARTS - m.parts.len()),
        strokes: MAX_STROKES - strokes,
        points: MAX_STROKE_POINTS - points,
    };
    let mut doc = doc.clone();
    put_local(&mut doc, Local { masks }.rounded());
    doc.ops.sort_by_key(Op::rank);
    doc.validate()?;
    Ok(LocalEdit {
        doc,
        mask,
        part,
        room,
    })
}

/// A new mask of one part, with no slider moved; its place in the list.
fn start(masks: &mut Vec<LocalMask>, part: MaskPart) -> usize {
    masks.push(LocalMask {
        parts: vec![part],
        invert: false,
        off: false,
        amount: 1.0,
        range: MaskRange::default(),
        adjust: LocalAdjust::default(),
    });
    masks.len() - 1
}

fn brush(op: PartOp, stroke: MaskStroke) -> MaskPart {
    MaskPart {
        op,
        invert: false,
        shape: MaskShape::Brush {
            strokes: vec![stroke],
        },
    }
}

/// The strokes of a brush that joins with `op`.
fn strokes_of(p: Option<&mut MaskPart>, op: PartOp) -> Option<&mut Vec<MaskStroke>> {
    match p {
        Some(MaskPart {
            op: o,
            invert: false,
            shape: MaskShape::Brush { strokes },
        }) if *o == op => Some(strokes),
        _ => None,
    }
}

/// Puts a stroke on a mask, where `erase` means the area as it is shown. A mask that is one brush keeps all its strokes in
/// it. Any other mask gets at its end a brush that adds and one that cuts out: erasing paints on the second one, and
/// painting also erases there, so going back and forth never needs a third. Returns the part painted on.
fn paint(m: &mut LocalMask, s: MaskStroke) -> usize {
    let erase = s.erase != m.invert;
    let stroke = |erase| MaskStroke { erase, ..s.clone() };
    if let [only] = m.parts.as_mut_slice() {
        if let Some(l) = strokes_of(Some(only), PartOp::Add) {
            l.push(stroke(erase));
            return 0;
        }
    }
    let mut end = m.parts.len();
    let cut = strokes_of(m.parts.last_mut(), PartOp::Subtract);
    if erase {
        match cut {
            Some(l) => l.push(stroke(false)),
            None => m.parts.push(brush(PartOp::Subtract, stroke(false))),
        }
        return m.parts.len() - 1;
    }
    if let Some(l) = cut {
        l.push(stroke(true));
        end -= 1;
    }
    let before = end.checked_sub(1);
    match strokes_of(before.and_then(|i| m.parts.get_mut(i)), PartOp::Add) {
        Some(l) => {
            l.push(stroke(false));
            end - 1
        }
        None => {
            m.parts.insert(end, brush(PartOp::Add, stroke(false)));
            end
        }
    }
}

/// How far a stored loop may be from the line drawn, as a fraction of the width: under one cell of a mask's grid.
const LOOP_TOLERANCE: f64 = 0.0005;

fn lasso(op: PartOp, pts: Vec<u16>) -> MaskPart {
    MaskPart {
        op,
        invert: false,
        shape: MaskShape::Lasso {
            loops: vec![MaskLoop { cut: false, pts }],
        },
    }
}

/// Puts a loop on a mask, where `cut` means the area as it is shown. A mask that is one lasso keeps all its loops in it;
/// on any other the loop joins the lasso at the end that does the same, or is a new part. Returns the part.
fn enclose(m: &mut LocalMask, cut: bool, pts: Vec<u16>) -> usize {
    let op = if cut != m.invert {
        PartOp::Subtract
    } else {
        PartOp::Add
    };
    let only = m.parts.len() == 1;
    match m.parts.last_mut() {
        Some(MaskPart {
            op: o,
            invert: false,
            shape: MaskShape::Lasso { loops },
        }) if *o == op || only => loops.push(MaskLoop { cut: *o != op, pts }),
        _ => m.parts.push(lasso(op, pts)),
    }
    m.parts.len() - 1
}

/// Takes back what the newest `paint` did; brushes left empty go. False when the mask does not end in a brush.
fn unpaint(parts: &mut Vec<MaskPart>) -> bool {
    if let Some(cut) = strokes_of(parts.last_mut(), PartOp::Subtract) {
        let newest = cut.pop();
        // An erased stroke in the cutting brush is the second half of painting.
        if let Some(s) = newest.filter(|s| s.erase) {
            let twin = MaskStroke { erase: false, ..s };
            let add = parts.len().checked_sub(2).and_then(|i| parts.get_mut(i));
            if let Some(l) = strokes_of(add, PartOp::Add) {
                l.pop_if(|t| *t == twin);
            }
        }
    } else if let Some(l) = strokes_of(parts.last_mut(), PartOp::Add) {
        l.pop();
    } else {
        return false;
    }
    let empty =
        |p: &MaskPart| matches!(&p.shape, MaskShape::Brush { strokes } if strokes.is_empty());
    // The first part stays while others build on it, even when it is an empty brush.
    let mut i = 0;
    parts.retain(|p| {
        i += 1;
        i == 1 || !empty(p)
    });
    if matches!(parts.as_slice(), [only] if empty(only)) {
        parts.clear();
    }
    true
}

/// The points of a stroke as stored: those that keep the line within `tolerance` (a fraction of the width) of the one
/// drawn (Douglas-Peucker). `aspect` = height ÷ width of the decoded frame.
fn simplify(pts: &[[f64; 2]], aspect: f64, tolerance: f64) -> Result<Vec<u16>, EditError> {
    if pts.is_empty() || !pts.iter().flatten().all(|v| v.is_finite()) {
        return Err(arg("pts", "needs at least one place"));
    }
    if !(aspect.is_finite() && aspect > 0.0) {
        return Err(arg("aspect", "must be above 0"));
    }
    let top = f64::from(STROKE_GRID);
    let mut p: Vec<[u16; 2]> = pts
        .iter()
        .map(|p| p.map(|v| (v.clamp(0.0, 1.0) * top).round() as u16))
        .collect();
    p.dedup();
    let real = |p: &[u16; 2]| {
        let [x, y] = p.map(|v| f64::from(v) / top);
        (x, y * aspect)
    };
    let mut keep = vec![false; p.len()];
    let mut open = vec![(0, p.len() - 1)];
    while let Some((a, b)) = open.pop() {
        for i in [a, b] {
            if let Some(k) = keep.get_mut(i) {
                *k = true;
            }
        }
        let (Some(from), Some(to)) = (p.get(a).map(real), p.get(b).map(real)) else {
            continue;
        };
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len2 = (dx * dx + dy * dy).max(f64::MIN_POSITIVE);
        let far = (a + 1..b)
            .filter_map(|i| {
                let (x, y) = real(p.get(i)?);
                let (ex, ey) = (x - from.0, y - from.1);
                let t = ((ex * dx + ey * dy) / len2).clamp(0.0, 1.0);
                Some((i, (ex - t * dx).hypot(ey - t * dy)))
            })
            .max_by(|m, n| m.1.total_cmp(&n.1));
        if let Some((i, _)) = far.filter(|f| f.1 > tolerance) {
            open.extend([(a, i), (i, b)]);
        }
    }
    let mut kept = keep.iter();
    p.retain(|_| kept.next() == Some(&true));
    p.dedup();
    Ok(p.into_iter().flatten().collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(doc: &EditDoc, op: serde_json::Value) -> Result<LocalEdit, EditError> {
        local_edit(doc, serde_json::from_value(op).unwrap())
    }

    fn mask(shape: serde_json::Value) -> serde_json::Value {
        json!({ "parts": [{ "shape": shape }] })
    }

    fn linear() -> serde_json::Value {
        mask(json!({ "linear": { "x0": 0.5, "y0": 0, "x1": 0.5, "y1": 0.5 } }))
    }

    fn person() -> serde_json::Value {
        mask(json!({ "subject": { "model": "m" } }))
    }

    fn stroke(mask: Option<usize>, erase: bool, x: f64) -> serde_json::Value {
        json!({ "kind": "add_stroke", "mask": mask, "r": 0.05, "soft": 0.5, "erase": erase,
            "pts": [[x, 0.5]], "aspect": 0.6667 })
    }

    /// Per part of mask 0: `+` or `-`, then per brush stroke its first x, `e` before an erased one.
    fn parts(d: &EditDoc) -> Vec<String> {
        let one = |p: &MaskPart| {
            let sign = if p.op == PartOp::Add { "+" } else { "-" };
            let MaskShape::Brush { strokes } = &p.shape else {
                return format!("{sign}shape");
            };
            let s = strokes.iter().map(|s| {
                let x = (f64::from(s.pts[0]) / 409.5).round();
                format!(" {}{x}", if s.erase { "e" } else { "" })
            });
            format!("{sign}{}", s.collect::<String>())
        };
        d.masks()[0].parts.iter().map(one).collect()
    }

    /// Per part of mask 0: `+` or `-`, then `o` per loop that adds to its lasso and `x` per loop that cuts.
    fn loops(d: &EditDoc) -> Vec<String> {
        let one = |p: &MaskPart| {
            let sign = if p.op == PartOp::Add { "+" } else { "-" };
            let MaskShape::Lasso { loops } = &p.shape else {
                return format!("{sign}shape");
            };
            let marks = loops.iter().map(|l| if l.cut { 'x' } else { 'o' });
            format!("{sign}{}", marks.collect::<String>())
        };
        d.masks()[0].parts.iter().map(one).collect()
    }

    #[test]
    fn s15_e20_a_loop_starts_a_mask_adds_to_it_and_cuts_out_of_it() {
        let square = json!([[0.2, 0.2], [0.6, 0.2], [0.6, 0.6], [0.2, 0.6], [0.2, 0.2]]);
        let draw = |d: &EditDoc, mask: Option<usize>, cut: bool| {
            run(
                d,
                json!({ "kind": "add_loop", "mask": mask, "cut": cut, "pts": square, "aspect": 0.6667 }),
            )
        };
        let a = draw(&EditDoc::default(), None, false).unwrap();
        assert_eq!((a.mask, a.part, a.doc.v), (Some(0), Some(0), 3));
        // Four corners: the end of the drag is the start again.
        let room = (MAX_STROKES - 1, MAX_STROKE_POINTS - 4);
        assert_eq!((a.room.strokes, a.room.points), room);
        assert_eq!(
            EditDoc::parse(&a.doc.to_canonical_json()).unwrap(),
            crate::edit::Loaded::Current(a.doc.clone())
        );
        let b = draw(&draw(&a.doc, Some(0), true).unwrap().doc, Some(0), false).unwrap();
        assert_eq!(loops(&b.doc), ["+oxo"]);

        // On another shape, cutting must reach that shape too, so it is a part of its own.
        let grad = run(
            &EditDoc::default(),
            json!({ "kind": "add_mask", "new": linear() }),
        );
        let mut d = grad.unwrap().doc;
        for cut in [false, true, true, false] {
            d = draw(&d, Some(0), cut).unwrap().doc;
        }
        assert_eq!(loops(&d), ["+shape", "+o", "-oo", "+o"]);

        // Add and cut mean the area as it is shown.
        let inverted = json!({ "kind": "set_invert", "mask": 0, "invert": true });
        let inv = run(&a.doc, inverted).unwrap();
        let shown = draw(&inv.doc, Some(0), false).unwrap();
        assert_eq!(loops(&shown.doc), ["+ox"]);

        let code = |r: Result<LocalEdit, EditError>| r.unwrap_err().code();
        assert_eq!(code(draw(&EditDoc::default(), None, true)), "E_ARG");
        for pts in [
            json!([[0.1, 0.1]]),
            json!([[0.1, 0.1], [0.5, 0.5], [0.1, 0.1]]),
        ] {
            let op = json!({ "kind": "add_loop", "cut": false, "pts": pts, "aspect": 1 });
            assert_eq!(code(run(&EditDoc::default(), op)), "E_ARG");
        }
    }

    #[test]
    fn s05_a71_the_mask_list() {
        let empty = EditDoc::default();
        let a = run(&empty, json!({ "kind": "add_mask", "new": linear() })).unwrap();
        assert_eq!((a.mask, a.room.masks, a.room.parts), (Some(0), 7, 5));
        assert_eq!(a.doc.v, 3);
        let set = |d: &EditDoc, mut op: serde_json::Value| {
            op["mask"] = json!(0);
            run(d, op)
        };
        let v = set(
            &a.doc,
            json!({ "kind": "set_slider", "slider": "exposure_ev", "value": 1.00004 }),
        );
        let v = v.unwrap();
        assert_eq!(v.doc.masks()[0].adjust.exposure_ev, 1.0);
        let b = set(&v.doc, json!({ "kind": "duplicate_mask" })).unwrap();
        assert_eq!((b.mask, b.doc.masks().len()), (Some(1), 2));
        assert_eq!(b.doc.masks()[0], b.doc.masks()[1]);
        let range = json!({ "luma": [0, 0.1, 0.8, 1] });
        for (op, want) in [
            (
                json!({ "kind": "set_amount", "amount": 0.5 }),
                json!({ "amount": 0.5 }),
            ),
            (
                json!({ "kind": "set_invert", "invert": true }),
                json!({ "invert": true }),
            ),
            (
                json!({ "kind": "set_off", "off": true }),
                json!({ "off": true }),
            ),
            (
                json!({ "kind": "set_range", "range": range }),
                json!({ "range": { "luma": [0.0, 0.1, 0.8, 1.0] } }),
            ),
        ] {
            let got = set(&a.doc, op).unwrap();
            let mut m = serde_json::to_value(&got.doc.masks()[0]).unwrap();
            m.as_object_mut().unwrap().remove("parts");
            assert_eq!((m, got.mask), (want, Some(0)));
        }
        let r = set(&v.doc, json!({ "kind": "reset_sliders" })).unwrap();
        assert_eq!(r.doc, a.doc);

        // Removing selects the mask that took its place, then the last one, then none; the last one leaves no trace.
        let c = run(&b.doc, json!({ "kind": "remove_mask", "mask": 1 })).unwrap();
        assert_eq!((c.mask, &c.doc), (Some(0), &v.doc));
        let c = set(&c.doc, json!({ "kind": "remove_mask" })).unwrap();
        assert_eq!((c.mask, &c.doc), (None, &empty));
        let c = run(&b.doc, json!({ "kind": "clear" })).unwrap();
        assert_eq!((c.mask, c.doc, c.room.masks), (None, empty.clone(), 8));
        let same = run(&b.doc, json!({ "kind": "read", "mask": 1 })).unwrap();
        assert_eq!((same.mask, same.doc), (Some(1), b.doc));

        for (op, code) in [
            (
                json!({ "kind": "set_slider", "slider": "dehaze", "value": 1 }),
                "E_ARG",
            ),
            (
                json!({ "kind": "set_slider", "slider": "tint", "value": 101 }),
                "E_DOC_INVALID",
            ),
            (json!({ "kind": "undo_stroke" }), "E_ARG"),
            (json!({ "kind": "remove_part", "part": 0 }), "E_ARG"),
            (json!({ "kind": "remove_part", "part": 1 }), "E_ARG"),
        ] {
            assert_eq!(set(&a.doc, op).unwrap_err().code(), code);
        }
        for op in [
            "read",
            "remove_mask",
            "duplicate_mask",
            "undo_stroke",
            "reset_sliders",
        ] {
            let e = run(&empty, json!({ "kind": op, "mask": 0 })).unwrap_err();
            assert_eq!(e.code(), "E_ARG", "{op}");
        }
    }

    #[test]
    fn s05_a72_shapes_stay_storable() {
        let d = run(
            &EditDoc::default(),
            json!({ "kind": "add_mask", "new": linear() }),
        )
        .unwrap();
        let radial = |x: f64, rx: f64, angle: f64| json!({ "radial": { "x": x, "y": 0.5, "rx": rx, "ry": 0.2, "angle": angle, "feather": 0.5 } });
        let new = json!({ "op": "subtract", "shape": radial(0.5, 0.1, 0.0) });
        let d = run(&d.doc, json!({ "kind": "add_part", "mask": 0, "new": new })).unwrap();
        assert_eq!((d.part, d.room.parts), (Some(1), 4));
        let set = |part, shape| {
            run(
                &d.doc,
                json!({ "kind": "set_shape", "mask": 0, "part": part, "shape": shape }),
            )
        };
        // A drag may go past every limit.
        let far = set(1, radial(9.0, 0.0, 190.0)).unwrap();
        let MaskShape::Radial { x, rx, angle, .. } = far.doc.masks()[0].parts[1].shape else {
            panic!("a radial")
        };
        assert_eq!((x, rx, angle, far.part), (2.0, 0.001, -170.0, Some(1)));
        assert_eq!(set(0, radial(0.5, 0.1, 0.0)).unwrap_err().code(), "E_ARG");
        let point = json!({ "linear": { "x0": 0.5, "y0": 0.5, "x1": 0.5, "y1": 0.5 } });
        assert_eq!(set(0, point).unwrap_err().code(), "E_DOC_INVALID");
        // The ellipse is cut out of the gradient, which cannot go before it.
        let remove = |part| {
            run(
                &d.doc,
                json!({ "kind": "remove_part", "mask": 0, "part": part }),
            )
        };
        assert_eq!(remove(0).unwrap_err().code(), "E_ARG");
        assert_eq!(remove(1).unwrap().doc.masks()[0].parts.len(), 1);
    }

    #[test]
    fn s05_a73_paint_erase_and_undo() {
        let empty = EditDoc::default();
        assert_eq!(
            run(&empty, stroke(None, true, 0.1)).unwrap_err().code(),
            "E_ARG"
        );
        // The first stroke makes the mask; a brush alone keeps its strokes together.
        let a = run(&empty, stroke(None, false, 0.1)).unwrap();
        assert_eq!(
            (a.mask, a.part, a.room.strokes, a.room.points),
            (Some(0), Some(0), 399, 7999)
        );
        let b = run(&a.doc, stroke(Some(0), true, 0.2)).unwrap();
        assert_eq!(parts(&b.doc), ["+ 1 e2"]);
        let undo = json!({ "kind": "undo_stroke", "mask": 0 });
        assert_eq!(run(&b.doc, undo.clone()).unwrap().doc, a.doc);
        let gone = run(&a.doc, undo.clone()).unwrap();
        assert_eq!((gone.mask, gone.doc), (None, empty.clone()));

        // On another shape: any order needs two brushes, and undo goes back step by step.
        let start = |new| {
            run(&empty, json!({ "kind": "add_mask", "new": new }))
                .unwrap()
                .doc
        };
        for (invert, plan) in [
            (
                false,
                [
                    (false, vec!["+shape", "+ 1"]),
                    (true, vec!["+shape", "+ 1", "- 2"]),
                    (false, vec!["+shape", "+ 1 3", "- 2 e3"]),
                    (true, vec!["+shape", "+ 1 3", "- 2 e3 4"]),
                    (false, vec!["+shape", "+ 1 3 5", "- 2 e3 4 e5"]),
                ],
            ),
            // Inside out, painting takes from the shapes and erasing adds to them.
            (
                true,
                [
                    (false, vec!["+shape", "- 1"]),
                    (true, vec!["+shape", "+ 2", "- 1 e2"]),
                    (false, vec!["+shape", "+ 2", "- 1 e2 3"]),
                    (true, vec!["+shape", "+ 2 4", "- 1 e2 3 e4"]),
                    (false, vec!["+shape", "+ 2 4", "- 1 e2 3 e4 5"]),
                ],
            ),
        ] {
            let first = start(person());
            let first = run(
                &first,
                json!({ "kind": "set_invert", "mask": 0, "invert": invert }),
            );
            let mut docs = vec![first.unwrap().doc];
            for (i, (erase, want)) in plan.into_iter().enumerate() {
                let x = (i + 1) as f64 / 10.0;
                let got = run(docs.last().unwrap(), stroke(Some(0), erase, x)).unwrap();
                assert_eq!(parts(&got.doc), want);
                docs.push(got.doc);
            }
            while let Some(d) = docs.pop() {
                let back = run(&d, undo.clone());
                match docs.last() {
                    Some(before) => assert_eq!(&back.unwrap().doc, before),
                    None => assert_eq!(back.unwrap_err().code(), "E_ARG"),
                }
            }
        }
        // With the shape under the brushes gone, undo still leaves a valid document at every step.
        let mut d = start(person());
        for (erase, x) in [(true, 0.1), (false, 0.2)] {
            d = run(&d, stroke(Some(0), erase, x)).unwrap().doc;
        }
        d = run(&d, json!({ "kind": "remove_part", "mask": 0, "part": 0 }))
            .unwrap()
            .doc;
        assert_eq!(parts(&d), ["+ 2", "- 1 e2"]);
        d = run(&d, undo.clone()).unwrap().doc;
        assert_eq!(parts(&d), ["+", "- 1"]);
        assert_eq!(run(&d, undo).unwrap().doc, empty);
    }

    #[test]
    fn s05_a74_a_stroke_keeps_its_line_with_few_points() {
        let circle: Vec<[f64; 2]> = (0..=2000)
            .map(|i| {
                let a = f64::from(i) / 2000.0 * std::f64::consts::TAU;
                [0.5 + 0.3 * a.cos(), 0.5 + 0.45 * a.sin()]
            })
            .collect();
        let (aspect, r) = (2.0 / 3.0, 0.02);
        let kept = simplify(&circle, aspect, r / 8.0).unwrap();
        println!("circle: {} points", kept.len() / 2);
        assert!((10..=40).contains(&(kept.len() / 2)), "{}", kept.len() / 2);
        let real = |x: f64, y: f64| (x, y * aspect);
        let line: Vec<(f64, f64)> = kept
            .chunks(2)
            .map(|c| real(f64::from(c[0]) / 4095.0, f64::from(c[1]) / 4095.0))
            .collect();
        for [x, y] in circle {
            let (x, y) = real(x, y);
            let off = line.windows(2).map(|w| {
                let ((ax, ay), (bx, by)) = (w[0], w[1]);
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (x - ax - t * dx).hypot(y - ay - t * dy)
            });
            // The tolerance and one step of the stored grid.
            assert!(off.fold(f64::MAX, f64::min) <= r / 8.0 + 1.0 / 4095.0);
        }
        // A held click is one point; places off the photo go to its edge.
        assert_eq!(
            simplify(&[[0.5, 0.5]; 9], aspect, 0.001).unwrap(),
            [2048, 2048]
        );
        assert_eq!(
            simplify(&[[-1.0, 0.0], [3.0, 1.0]], aspect, 0.001).unwrap(),
            [0, 0, 4095, 4095]
        );
        assert!(simplify(&[], aspect, 0.001).is_err());
        assert!(simplify(&[[f64::NAN, 0.0]], aspect, 0.001).is_err());
        assert!(simplify(&[[0.0, 0.0]], 0.0, 0.001).is_err());
    }

    /// Every limit is refused in words of its own, whatever reaches it.
    #[test]
    fn s05_a75_a_full_photo_says_so() {
        let many = |n: usize, strokes: usize, points: usize| {
            let s = json!({ "r": 0.1, "soft": 0, "pts": vec![1; points * 2] });
            let m = mask(json!({ "brush": { "strokes": vec![s; strokes] } }));
            let d = json!({ "v": 3, "ops": [{ "local": { "masks": vec![m; n] } }] });
            serde_json::from_value::<EditDoc>(d).unwrap()
        };
        let why = |d: &EditDoc, op| {
            let e = run(d, op).unwrap_err();
            assert_eq!(e.code(), "E_MASK_LIMIT");
            e.to_string()
        };
        let masks = "A photo can have 8 masks. Delete one to add another.";
        let full = many(8, 1, 1);
        assert_eq!(
            why(&full, json!({ "kind": "add_mask", "new": linear() })),
            masks
        );
        assert_eq!(
            why(&full, json!({ "kind": "duplicate_mask", "mask": 0 })),
            masks
        );
        assert_eq!(why(&full, stroke(None, false, 0.5)), masks);
        let brushes =
            "This photo has no room for more brush strokes and lasso lines. Undo some or delete a mask.";
        for d in [many(1, 400, 1), many(1, 1, 8000)] {
            assert_eq!(why(&d, stroke(Some(0), false, 0.5)), brushes);
            assert_eq!(
                why(&d, json!({ "kind": "duplicate_mask", "mask": 0 })),
                brushes
            );
        }
        let mut d = run(
            &EditDoc::default(),
            json!({ "kind": "add_mask", "new": linear() }),
        )
        .unwrap();
        let part = json!({ "kind": "add_part", "mask": 0, "new": linear()["parts"][0] });
        for left in (0..5).rev() {
            d = run(&d.doc, part.clone()).unwrap();
            assert_eq!(d.room.parts, left);
        }
        let parts = "A mask can have 6 shapes. Remove one to add another.";
        assert_eq!(why(&d.doc, part), parts);
        assert_eq!(why(&d.doc, stroke(Some(0), true, 0.5)), parts);
    }
}
