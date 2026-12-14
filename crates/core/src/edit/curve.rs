// SPDX-License-Identifier: GPL-3.0-or-later
//! The tone curve's point rules (S01 §3.2) as edits of one channel, and the line drawn for it.
use super::{curve_of_doc, put_curve, round4, EditDoc, EditError, Op};
use serde::{Deserialize, Serialize};

pub const IDENTITY: [[f64; 2]; 2] = [[0.0, 0.0], [1.0, 1.0]];
/// x increases by at least this per point (S01 §3.2).
pub const MIN_DX: f64 = 1.0 / 1024.0;
pub const MAX_POINTS: usize = 16;
/// Points on the drawn line.
pub const SAMPLES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CurveChannel {
    Luma,
    R,
    G,
    B,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CurveOp {
    /// No change.
    Read,
    /// Point `index` toward (x, y), absolute 0..1.
    Move { index: usize, x: f64, y: f64 },
    /// A new point; refused (index None) when the channel is full or the point too close to another.
    Insert { x: f64, y: f64 },
    /// On the chord at the middle of the widest x gap (the first wins ties).
    Add,
    /// Interior points only; an end point is a no-op.
    Remove { index: usize },
    /// The channel absent.
    Reset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CurveEdit {
    /// The input document with the channel changed; an identity channel is absent. Not canonicalised.
    pub doc: EditDoc,
    /// The channel's points after the op (the identity when absent).
    pub points: Vec<[f64; 2]>,
    /// The moved or inserted point; None for read, remove, reset, or a refused insert or add.
    pub index: Option<usize>,
    /// `SAMPLES` values at x = i/127, through the renderer's own table and lookup.
    pub samples: Vec<f32>,
    /// The channel has fewer than `MAX_POINTS` points (enables "Add point").
    pub can_add: bool,
}

fn r4(v: f64) -> f64 {
    round4(v.clamp(0.0, 1.0))
}

fn x_of(p: Option<&[f64; 2]>) -> Option<f64> {
    p.map(|&[x, _]| x)
}

/// `p` with point `i` toward (x, y): an interior point stays `MIN_DX` clear of its neighbours, an end point keeps its x.
fn move_point(p: &[[f64; 2]], i: usize, x: f64, y: f64) -> Vec<[f64; 2]> {
    let mut out = p.to_vec();
    let prev = i.checked_sub(1).and_then(|j| x_of(p.get(j)));
    let next = x_of(p.get(i + 1));
    let nx = match (prev, next, x_of(p.get(i))) {
        (Some(a), Some(b), _) => r4(x).max(a + MIN_DX).min(b - MIN_DX),
        (_, _, Some(own)) => own,
        _ => return out,
    };
    if let Some(pt) = out.get_mut(i) {
        *pt = [nx, r4(y)];
    }
    out
}

/// `p` with a point at (x, y) in x order and its index; None when full or within `MIN_DX` of a neighbour.
fn insert_point(p: &[[f64; 2]], x: f64, y: f64) -> Option<(Vec<[f64; 2]>, usize)> {
    if p.len() >= MAX_POINTS {
        return None;
    }
    let nx = r4(x);
    let i = p.iter().position(|&[px, _]| px > nx)?;
    let prev = x_of(p.get(i.checked_sub(1)?))?;
    let next = x_of(p.get(i))?;
    if nx - prev < MIN_DX || next - nx < MIN_DX {
        return None;
    }
    let mut out = p.to_vec();
    out.insert(i, [nx, r4(y)]);
    Some((out, i))
}

/// The middle of the chord over the widest x gap; the first gap wins ties.
fn widest_mid(p: &[[f64; 2]]) -> (f64, f64) {
    let mut best: Option<(f64, (f64, f64))> = None;
    for w in p.windows(2) {
        if let [[ax, ay], [bx, by]] = w {
            let d = bx - ax;
            if best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, ((ax + bx) / 2.0, (ay + by) / 2.0)));
            }
        }
    }
    best.map_or((0.5, 0.5), |(_, mid)| mid)
}

/// `doc` with one channel of the tone curve edited by `op`. `index >= points` for a move or remove is `E_ARG`.
pub fn curve_edit(
    doc: &EditDoc,
    channel: CurveChannel,
    op: CurveOp,
) -> Result<CurveEdit, EditError> {
    let curve = curve_of_doc(doc);
    let stored = match channel {
        CurveChannel::Luma => &curve.luma,
        CurveChannel::R => &curve.r,
        CurveChannel::G => &curve.g,
        CurveChannel::B => &curve.b,
    };
    let pts: Vec<[f64; 2]> = stored.clone().unwrap_or_else(|| IDENTITY.to_vec());
    let check = |i: usize| {
        if i < pts.len() {
            Ok(())
        } else {
            Err(EditError::Arg {
                name: "index".to_string(),
                why: format!("no point {i}; the channel has {}", pts.len()),
            })
        }
    };
    let inserted = |r: Option<(Vec<[f64; 2]>, usize)>| match r {
        Some((p, i)) => (p, Some(i)),
        None => (pts.clone(), None),
    };
    let reset = matches!(op, CurveOp::Reset);
    let (new, index) = match op {
        CurveOp::Read => (pts.clone(), None),
        CurveOp::Move { index, x, y } => {
            check(index)?;
            (move_point(&pts, index, x, y), Some(index))
        }
        CurveOp::Insert { x, y } => inserted(insert_point(&pts, x, y)),
        CurveOp::Add => {
            let (x, y) = widest_mid(&pts);
            inserted(insert_point(&pts, x, y))
        }
        CurveOp::Remove { index } => {
            check(index)?;
            let mut p = pts.clone();
            if index > 0 && index + 1 < p.len() {
                p.remove(index);
            }
            (p, None)
        }
        CurveOp::Reset => (IDENTITY.to_vec(), None),
    };
    let mut out = doc.clone();
    // Reset always writes the slot, so a stored explicit identity becomes absent too.
    if reset || new != pts {
        let mut c = curve_of_doc(&out);
        let slot = (new != IDENTITY).then(|| new.clone());
        match channel {
            CurveChannel::Luma => c.luma = slot,
            CurveChannel::R => c.r = slot,
            CurveChannel::G => c.g = slot,
            CurveChannel::B => c.b = slot,
        }
        put_curve(&mut out, c);
        out.ops.sort_by_key(Op::rank);
        debug_assert!(
            out.validate().is_ok(),
            "curve edit left an invalid document"
        );
    }
    let line: Vec<[f32; 2]> = new.iter().map(|&[x, y]| [x as f32, y as f32]).collect();
    Ok(CurveEdit {
        doc: out,
        samples: crate::render::curve_samples(&line, SAMPLES),
        can_add: new.len() < MAX_POINTS,
        points: new,
        index,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::edit::Curve;
    use crate::render::{curve_samples, curve_table};

    fn luma(pts: &[[f64; 2]]) -> EditDoc {
        let mut d = EditDoc::default();
        put_curve(
            &mut d,
            Curve {
                luma: Some(pts.to_vec()),
                ..Default::default()
            },
        );
        d
    }

    fn run(doc: &EditDoc, op: CurveOp) -> CurveEdit {
        let out = curve_edit(doc, CurveChannel::Luma, op).unwrap();
        assert!(out.doc.validate().is_ok());
        out
    }

    fn f32s(p: &[[f64; 2]]) -> Vec<[f32; 2]> {
        p.iter().map(|&[x, y]| [x as f32, y as f32]).collect()
    }

    const S: [[f64; 2]; 4] = [[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]];
    const MID: [[f64; 2]; 3] = [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];

    #[test]
    fn s10_a57_curve_identity_samples_to_the_diagonal() {
        let s = curve_samples(&[[0., 0.], [1., 1.]], 5);
        for (got, want) in s.iter().zip([0.0, 0.25, 0.5, 0.75, 1.0]) {
            assert!((got - want).abs() < 1e-6, "{got} vs {want}");
        }
        let d = EditDoc::default();
        let out = run(&d, CurveOp::Read);
        assert_eq!(out.samples.len(), SAMPLES);
        assert_eq!(out.points, IDENTITY);
        assert_eq!(out.index, None);
        assert_eq!(out.doc, d);
    }

    #[test]
    fn s10_a57_curve_s_curve_samples_are_monotone_and_in_range() {
        let s = curve_samples(&f32s(&S), 64);
        assert!(s.windows(2).all(|w| w[1] >= w[0]));
        assert!(s.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn s10_a57_curve_samples_are_the_render_table() {
        let p = f32s(&S);
        let (s, t) = (curve_samples(&p, 1024), curve_table(&p));
        for (a, b) in s.iter().zip(&t) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
    }

    #[test]
    fn s10_a57_curve_move_keeps_x_order_and_the_ends_keep_x() {
        let d = luma(&MID);
        let mv = |index, x, y| run(&d, CurveOp::Move { index, x, y });
        let out = mv(1, 2.0, 0.7);
        assert_eq!(out.points, [[0.0, 0.0], [1.0 - MIN_DX, 0.7], [1.0, 1.0]]);
        assert_eq!(out.index, Some(1));
        assert_eq!(mv(1, -1.0, 0.7).points[1][0], MIN_DX);
        assert_eq!(mv(0, 0.3, 0.2).points[0], [0.0, 0.2]);
        assert_eq!(mv(2, 0.3, 1.5).points[2], [1.0, 1.0]);
        assert_eq!(mv(1, 0.33333, 0.66666).points[1], [0.3333, 0.6667]);
    }

    #[test]
    fn s10_a57_curve_move_is_the_same_from_any_doc_of_the_gesture() {
        let d0 = luma(&[[0., 0.], [0.4, 0.5], [0.7, 0.6], [1., 1.]]);
        let end = CurveOp::Move {
            index: 1,
            x: 0.2,
            y: 0.3,
        };
        let mid = run(
            &d0,
            CurveOp::Move {
                index: 1,
                x: 0.65,
                y: 0.9,
            },
        );
        assert_eq!(run(&d0, end), run(&mid.doc, end));
    }

    #[test]
    fn s10_a57_curve_insert_in_x_order_never_past_16_or_on_another() {
        let d = EditDoc::default();
        let out = run(&d, CurveOp::Insert { x: 0.25, y: 0.4 });
        assert_eq!(out.points, [[0.0, 0.0], [0.25, 0.4], [1.0, 1.0]]);
        assert_eq!(out.index, Some(1));
        let out = run(&d, CurveOp::Insert { x: 0.0, y: 0.4 });
        assert_eq!(
            (out.index, out.points, out.doc),
            (None, IDENTITY.to_vec(), d.clone())
        );
        let full: Vec<[f64; 2]> = (0..16).map(|i| [f64::from(i) / 15.0, 0.0]).collect();
        let out = run(&luma(&full), CurveOp::Insert { x: 0.51, y: 0.0 });
        assert_eq!((out.index, out.can_add), (None, false));
        let out = run(&luma(&MID), CurveOp::Insert { x: 0.5004, y: 0.5 });
        assert_eq!(out.index, None);
        let out = run(
            &d,
            CurveOp::Insert {
                x: 0.123456,
                y: 0.987654,
            },
        );
        assert_eq!(out.points[1], [0.1235, 0.9877]);
        assert_eq!(out.index, Some(1));
    }

    #[test]
    fn s10_a57_curve_add_uses_the_widest_gap_first_wins_ties() {
        let out = run(&EditDoc::default(), CurveOp::Add);
        assert_eq!(out.points, MID);
        assert_eq!(out.index, Some(1));
        assert!(out.doc.ops.iter().any(|o| matches!(o, Op::Curve(_))));
        let out = run(&out.doc, CurveOp::Add);
        assert_eq!(out.points[1], [0.25, 0.25]);
        assert_eq!(out.index, Some(1));
        let out = run(&luma(&[[0., 0.], [0.2, 0.6], [1., 1.]]), CurveOp::Add);
        assert_eq!(out.points, [[0., 0.], [0.2, 0.6], [0.6, 0.8], [1., 1.]]);
        assert_eq!(out.index, Some(2));
        let full: Vec<[f64; 2]> = (0..16).map(|i| [f64::from(i) / 15.0, 0.0]).collect();
        assert_eq!(run(&luma(&full), CurveOp::Add).index, None);
    }

    #[test]
    fn s10_a57_curve_remove_is_interior_only() {
        let d = luma(&[[0., 0.], [0.5, 0.7], [1., 1.]]);
        let out = run(&d, CurveOp::Remove { index: 1 });
        assert_eq!(out.points, IDENTITY);
        assert!(!out.doc.ops.iter().any(|o| matches!(o, Op::Curve(_))));
        for index in [0, 2] {
            let out = run(&d, CurveOp::Remove { index });
            assert_eq!((out.index, &out.doc), (None, &d));
        }
        for op in [
            CurveOp::Remove { index: 5 },
            CurveOp::Move {
                index: 5,
                x: 0.5,
                y: 0.5,
            },
        ] {
            let e = curve_edit(&d, CurveChannel::Luma, op).unwrap_err();
            assert!(matches!(e, EditError::Arg { .. }));
            assert_eq!(e.code(), "E_ARG");
        }
    }

    #[test]
    fn s10_a57_curve_identity_channel_is_absent_and_others_stay() {
        let mut d = luma(&[[0., 0.], [0.5, 0.7], [1., 1.]]);
        let both = Curve {
            luma: Some(vec![[0., 0.], [0.5, 0.7], [1., 1.]]),
            r: Some(vec![[0., 0.], [0.5, 0.2], [1., 1.]]),
            ..Default::default()
        };
        put_curve(&mut d, both);
        let out = run(&d, CurveOp::Remove { index: 1 });
        let c = curve_of_doc(&out.doc);
        assert_eq!(c.luma, None);
        assert!(c.r.is_some());
        let out = curve_edit(&out.doc, CurveChannel::R, CurveOp::Reset).unwrap();
        assert!(!out.doc.ops.iter().any(|o| matches!(o, Op::Curve(_))));
        let out = run(
            &luma(&[[0., 0.1], [1., 1.]]),
            CurveOp::Move {
                index: 0,
                x: 0.0,
                y: 0.0,
            },
        );
        assert_eq!(curve_of_doc(&out.doc).luma, None);
        // A stored explicit identity (parse keeps it; only prune drops it): Reset still makes it absent.
        let mut d = EditDoc::default();
        put_curve(
            &mut d,
            Curve {
                luma: Some(IDENTITY.to_vec()),
                ..Default::default()
            },
        );
        let out = run(&d, CurveOp::Reset);
        assert_eq!(curve_of_doc(&out.doc).luma, None);
    }

    #[test]
    fn s10_a57_curve_can_add_tracks_max_points() {
        let pts = |n: i32| -> Vec<[f64; 2]> {
            (0..n)
                .map(|i| {
                    [
                        f64::from(i) / f64::from(n - 1),
                        f64::from(i) / f64::from(n - 1),
                    ]
                })
                .collect()
        };
        assert!(run(&luma(&pts(15)), CurveOp::Read).can_add);
        assert!(!run(&luma(&pts(16)), CurveOp::Read).can_add);
    }

    #[test]
    fn s10_a57_curve_validator_uses_the_constants() {
        let pts = |n: i32| -> Vec<[f64; 2]> {
            (0..n)
                .map(|i| {
                    [
                        f64::from(i) / f64::from(n - 1),
                        f64::from(i) / f64::from(n - 1),
                    ]
                })
                .collect()
        };
        let e = luma(&pts(17)).validate().unwrap_err();
        assert!(
            matches!(&e, EditError::DocInvalid { why, .. } if why.contains("needs 2 to 16 points")),
            "{e:?}"
        );
        assert!(luma(&pts(16)).validate().is_ok());
        let e = luma(&[[0., 0.], [0.0005, 0.5], [1., 1.]])
            .validate()
            .unwrap_err();
        assert!(matches!(&e, EditError::DocInvalid { .. }));
    }
}
