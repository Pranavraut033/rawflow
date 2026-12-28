// SPDX-License-Identifier: GPL-3.0-or-later
//! Between the shown frame and the shapes of the masks (S03 §2.28): where a new shape goes, what lies under the
//! pointer, and where handles and outlines are drawn.
use super::{resolve_doc, Decoded, Engine, PreviewError, SessionId};
use crate::edit::{
    EditDoc, LocalAdjust, LocalMask, MaskLoop, MaskPart, MaskRange, MaskShape, PartOp,
};
use crate::geometry::Mapper;
use crate::local;
use crate::retouch::{to_frac, to_px};
use crate::subject;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the buttons of the Masks tool add; a brush starts with its first stroke (`LocalOp::AddStroke`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LocalKind {
    People,
    /// A gradient from the top that keeps to the brightness of the sky: no build has a sky model yet.
    Sky,
    Linear,
    Radial,
}

/// A place on the decoded frame, in the fractions a mask stores, −1..=2.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalPoint {
    pub x: f64,
    pub y: f64,
    /// Brightness 0..=1 as `MaskRange.luma` reads it; absent off the photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub luma: Option<f64>,
    /// 0..=360 as `HueRange.hue` reads it; absent off the photo and on grey, which no colour range takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hue: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalPoints {
    /// One per asked place, in order.
    pub points: Vec<LocalPoint>,
    /// The asked radius at the first place, as a fraction of the decoded width.
    pub r: f64,
    /// Height ÷ width of the decoded frame.
    pub aspect: f64,
}

/// What is drawn for one shape, as fractions of the shown frame's width and height, also outside 0..1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalMark {
    /// Gradient: where it is full, where it ends. Ellipse: its centre, then the ends of `rx`, `ry`, −`rx`, −`ry`.
    /// Brush and lasso: where they start. People and sky: none.
    pub handles: Vec<[f64; 2]>,
    /// Lines through these points in turn: the two ends of a gradient across the photo; the edge of an ellipse and
    /// where its soft edge starts; each loop of a lasso, closed.
    pub lines: Vec<Vec<[f64; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LocalMarks {
    /// Per mask, one entry per shape, both in list order.
    pub masks: Vec<Vec<LocalMark>>,
    /// Height ÷ width of the decoded frame.
    pub aspect: f64,
    /// Output size in pixels.
    pub ow: u32,
    pub oh: u32,
}

/// Points on each drawn line: enough for the bend of a lens and of an ellipse.
const LINE: usize = 65;

type Px = (f32, f32);

/// Within what a shape can store; past a perspective's horizon there is no place: the corner, not a NaN.
fn storable(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-1.0, 2.0)
    }
}

impl Engine {
    /// A new mask of `kind` for the photo as `doc` shows it. Gradient: full at the top, nothing from the middle.
    /// Ellipse: centred, half the frame wide and high. No slider is moved.
    pub fn local_new(
        &self,
        session: SessionId,
        doc: &EditDoc,
        kind: LocalKind,
    ) -> Result<LocalMask, PreviewError> {
        let mask = |shape, range| LocalMask {
            parts: vec![MaskPart {
                op: PartOp::Add,
                invert: false,
                shape,
            }],
            invert: false,
            off: false,
            amount: 1.0,
            range,
            adjust: LocalAdjust::default(),
        };
        if kind == LocalKind::People {
            let model = subject::MODEL_ID.to_string();
            return Ok(mask(MaskShape::Subject { model }, MaskRange::default()));
        }
        self.mapped(session, doc, false, |m, dec, (ow, oh)| {
            let lin = &dec.lin;
            let at = |u: f64, v: f64| m.map(to_px(u, ow), to_px(v, oh));
            let frac = |(x, y): Px| (storable(to_frac(x, lin.w)), storable(to_frac(y, lin.h)));
            if kind == LocalKind::Radial {
                let (c, a, b) = (at(0.5, 0.5), at(0.75, 0.5), at(0.5, 0.75));
                let (x, y) = frac(c);
                let r = |p: Px| f64::from((p.0 - c.0).hypot(p.1 - c.1)) / lin.w as f64;
                let shape = MaskShape::Radial {
                    x,
                    y,
                    rx: r(a).clamp(0.001, 2.0),
                    ry: r(b).clamp(0.001, 2.0),
                    angle: f64::from((a.1 - c.1).atan2(a.0 - c.0).to_degrees()),
                    feather: 0.5,
                };
                return mask(shape, MaskRange::default());
            }
            let ((x0, y0), (x1, y1)) = (frac(at(0.5, 0.0)), frac(at(0.5, 0.5)));
            let sky = kind == LocalKind::Sky;
            let range = MaskRange {
                luma: if sky {
                    sky_range(m, dec, (ow, oh))
                } else {
                    None
                },
                colour: None,
            };
            mask(MaskShape::Linear { x0, y0, x1, y1 }, range)
        })
    }

    /// `local_new` for the file at `path`, decoded in a temporary session that is closed on return.
    pub fn local_new_path(
        &self,
        path: &Path,
        doc: &EditDoc,
        kind: LocalKind,
    ) -> Result<LocalMask, PreviewError> {
        resolve_doc(doc)?;
        let id = self.open(path)?;
        let res = self.local_new(id, doc, kind);
        self.close(id);
        res
    }

    /// What lies on the decoded frame under each `(u, v)` of `at`, in fractions of the shown frame, on it or not
    /// (`uncropped` as in `DocRequest`), and how large the radius `r`, a fraction of the shown width, is there.
    pub fn local_points(
        &self,
        session: SessionId,
        doc: &EditDoc,
        at: &[[f64; 2]],
        r: f64,
        uncropped: bool,
    ) -> Result<LocalPoints, PreviewError> {
        self.mapped(session, doc, uncropped, |m, dec, (ow, oh)| {
            let lin = &dec.lin;
            let place = |[u, v]: [f64; 2]| m.map(to_px(u, ow), to_px(v, oh));
            let points = at.iter().map(|p| {
                let (x, y) = place(*p);
                let (x, y) = (storable(to_frac(x, lin.w)), storable(to_frac(y, lin.h)));
                let t = local::tone_at(&lin.px, lin.w, lin.h, dec.seen_ev(), x, y);
                LocalPoint {
                    x,
                    y,
                    luma: t.map(|t| f64::from(t.luma)),
                    hue: t.filter(|t| t.coloured() > 0.5).map(|t| f64::from(t.hue)),
                }
            });
            let size = at.first().map_or(0.0, |[u, v]| {
                let ((x, y), (ex, ey)) = (place([*u, *v]), place([u + r, *v]));
                f64::from((ex - x).hypot(ey - y)) / lin.w as f64
            });
            LocalPoints {
                points: points.collect(),
                r: if size.is_finite() { size } else { 0.0 },
                aspect: lin.h as f64 / lin.w as f64,
            }
        })
    }

    /// Handles and outlines of `doc`'s masks on the shown frame (`uncropped` as in `DocRequest`).
    pub fn local_marks(
        &self,
        session: SessionId,
        doc: &EditDoc,
        uncropped: bool,
    ) -> Result<LocalMarks, PreviewError> {
        self.mapped(session, doc, uncropped, |m, dec, (ow, oh)| {
            let (w, h) = (dec.lin.w, dec.lin.h);
            let place = |(x, y): Px| {
                let (px, py) = m.unmap(x, y);
                (px.is_finite() && py.is_finite()).then(|| [to_frac(px, ow), to_frac(py, oh)])
            };
            let mark = |p: &MaskPart| {
                let (handles, lines) = outline(&p.shape, w, h);
                LocalMark {
                    // Past a strong perspective's horizon there is no place: well off the frame instead of a NaN.
                    handles: handles
                        .into_iter()
                        .map(|p| place(p).unwrap_or([-1.0; 2]))
                        .collect(),
                    lines: lines
                        .into_iter()
                        .map(|l| l.into_iter().filter_map(place).collect())
                        .collect(),
                }
            };
            LocalMarks {
                masks: doc
                    .masks()
                    .iter()
                    .map(|k| k.parts.iter().map(mark).collect())
                    .collect(),
                aspect: h as f64 / w as f64,
                ow: ow as u32,
                oh: oh as u32,
            }
        })
    }
}

/// The brightness the sky starts at: soft below the median of the top tenth of the shown frame, open above it, so
/// that clouds stay in. `None` for a sky too dark to tell from the ground.
fn sky_range(m: &Mapper, dec: &Decoded, (ow, oh): (usize, usize)) -> Option<[f64; 4]> {
    let lin = &dec.lin;
    let mut seen: Vec<f32> = (0..8 * 32)
        .filter_map(|i| {
            let (u, v) = (
                (f64::from(i % 32) + 0.5) / 32.0,
                (f64::from(i / 32) + 0.5) / 80.0,
            );
            let (x, y) = m.map(to_px(u, ow), to_px(v, oh));
            let (x, y) = (to_frac(x, lin.w), to_frac(y, lin.h));
            local::tone_at(&lin.px, lin.w, lin.h, dec.seen_ev(), x, y).map(|t| t.luma)
        })
        .collect();
    seen.sort_by(f32::total_cmp);
    let mid = f64::from(*seen.get(seen.len() / 2)?);
    (mid > 0.15).then(|| [(mid - 0.3).max(0.0), mid - 0.15, 1.0, 1.0])
}

/// The handles and lines of `LocalMark`, in decoded pixels of a `w × h` frame.
fn outline(s: &MaskShape, w: usize, h: usize) -> (Vec<Px>, Vec<Vec<Px>>) {
    let (fw, fh) = (w as f32, h as f32);
    let steps = || (0..LINE).map(|i| i as f32 / (LINE - 1) as f32);
    match s {
        MaskShape::Linear { x0, y0, x1, y1 } => {
            let ends = [
                (to_px(*x0, w), to_px(*y0, h)),
                (to_px(*x1, w), to_px(*y1, h)),
            ];
            let [a, b] = ends;
            let across = (a.1 - b.1, b.0 - a.0);
            let line = |p: &Px| {
                // The stretch of `p + t · across` on the photo.
                let (mut from, mut to) = (f32::MIN, f32::MAX);
                for (at, dir, size) in [(p.0, across.0, fw), (p.1, across.1, fh)] {
                    let (lo, hi) = (-0.5 - at, size - 0.5 - at);
                    if dir != 0.0 {
                        from = from.max((lo / dir).min(hi / dir));
                        to = to.min((lo / dir).max(hi / dir));
                    } else if lo > 0.0 || hi < 0.0 {
                        return Vec::new();
                    }
                }
                if from >= to {
                    return Vec::new();
                }
                let at = |t: f32| (p.0 + t * across.0, p.1 + t * across.1);
                steps().map(|i| at(from + i * (to - from))).collect()
            };
            (ends.to_vec(), ends.iter().map(line).collect())
        }
        MaskShape::Radial {
            x,
            y,
            rx,
            ry,
            angle,
            feather,
        } => {
            let c = (to_px(*x, w), to_px(*y, h));
            let (rx, ry) = (*rx as f32 * fw, *ry as f32 * fw);
            let (sin, cos) = (*angle as f32).to_radians().sin_cos();
            let at = |a: f32, b: f32| {
                let (a, b) = (a * rx, b * ry);
                (c.0 + a * cos - b * sin, c.1 + a * sin + b * cos)
            };
            let ring = |r: f32| {
                let on = |t: f32| (t * std::f32::consts::TAU).sin_cos();
                steps().map(|t| at(r * on(t).1, r * on(t).0)).collect()
            };
            let mut lines: Vec<Vec<Px>> = vec![ring(1.0)];
            if *feather > 0.0 && *feather < 1.0 {
                lines.push(ring(1.0 - *feather as f32));
            }
            let ends = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
            let handles = std::iter::once(c).chain(ends.map(|(a, b)| at(a, b)));
            (handles.collect(), lines)
        }
        MaskShape::Brush { strokes } => {
            let top = f64::from(crate::edit::local::STROKE_GRID);
            let start = strokes.first().and_then(|s| match s.pts.as_slice() {
                [x, y, ..] => Some((to_px(f64::from(*x) / top, w), to_px(f64::from(*y) / top, h))),
                _ => None,
            });
            (start.into_iter().collect(), Vec::new())
        }
        MaskShape::Lasso { loops } => {
            let top = f64::from(crate::edit::local::STROKE_GRID);
            let line = |l: &MaskLoop| {
                let places = l.pts.chunks_exact(2).filter_map(|c| match c {
                    [x, y] => Some((to_px(f64::from(*x) / top, w), to_px(f64::from(*y) / top, h))),
                    _ => None,
                });
                let mut line: Vec<Px> = places.collect();
                line.extend(line.first().copied());
                line
            };
            let lines: Vec<_> = loops.iter().map(line).collect();
            let start = lines.first().and_then(|l| l.first()).copied();
            (start.into_iter().collect(), lines)
        }
        MaskShape::Subject { .. } | MaskShape::Sky { .. } => (Vec::new(), Vec::new()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::super::lock;
    use super::*;
    use crate::edit::{local_edit, LocalOp};
    use crate::render::Linear;

    const W: usize = 1200;
    const H: usize = 800;

    /// Decoded left to right (shown top to bottom at orientation 6): a bright blue third, then dark green.
    fn session(e: &Engine, orientation: u16, knots: Option<Vec<f32>>) -> SessionId {
        let px = (0..W * H).map(|i| {
            if i % W < W / 3 {
                [0.2, 0.4, 0.8]
            } else {
                [0.02, 0.05, 0.02]
            }
        });
        let lin = Linear {
            px: px.collect(),
            w: W,
            h: H,
            orientation,
            raw: false,
            knots,
            cam: None,
        };
        e.open_linear(lin).unwrap()
    }

    fn doc(sets: &[(&str, &str)]) -> EditDoc {
        let mut d = EditDoc::default();
        for (k, v) in sets {
            d.set(k, v).unwrap();
        }
        d
    }

    const TURNED: [(&str, &str); 5] = [
        ("geometry.straighten", "4"),
        ("geometry.rotate", "90"),
        ("geometry.flip_h", "true"),
        ("geometry.vertical", "12"),
        ("geometry.crop", "0.1,0.2,0.7,0.6"),
    ];

    /// S03-A68: a handle dragged to a place comes back there, also past every side of the photo.
    #[test]
    fn s03_a68_points_and_marks_are_inverse() {
        let e = Engine::new(false);
        let s = session(&e, 6, Some(vec![1.0, 0.98, 0.93]));
        let d = doc(&TURNED);
        let places = [[0.4, 0.3], [-0.5, 0.5], [1.5, 0.4], [0.5, -0.6], [0.6, 1.5]];
        for uncropped in [false, true] {
            let got = e.local_points(s, &d, &places, 0.02, uncropped).unwrap();
            assert!(got
                .points
                .iter()
                .any(|p| !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y)));
            assert_eq!(got.aspect, H as f64 / W as f64);
            // The radius of the shown frame's width, in decoded widths; the perspective and the lens stretch it a little.
            let marks = |d: &EditDoc| e.local_marks(s, d, uncropped).unwrap();
            let ow = f64::from(marks(&d).ow);
            assert!(
                (got.r * W as f64 / (0.02 * ow) - 1.0).abs() < 0.3,
                "{}",
                got.r
            );
            for (p, q) in got.points.iter().zip(places).skip(1) {
                let first = got.points[0];
                let shape = MaskShape::Linear {
                    x0: first.x,
                    y0: first.y,
                    x1: p.x,
                    y1: p.y,
                };
                let mut new = e.local_new(s, &d, LocalKind::Linear).unwrap();
                new.parts[0].shape = shape;
                let with = local_edit(&d, LocalOp::AddMask { new }).unwrap().doc;
                let m = marks(&with);
                let handles = &m.masks[0][0].handles;
                for (got, want) in handles.iter().zip([places[0], q]) {
                    let off = ((got[0] - want[0]) * f64::from(m.ow))
                        .hypot((got[1] - want[1]) * f64::from(m.oh));
                    // Numbers are stored on a 1e-4 grid.
                    assert!(off < 0.5, "{want:?} came back as {got:?}");
                }
            }
        }
    }

    /// A line drawn on a turned, cropped photo is shown again where it was drawn, closed.
    #[test]
    fn s15_e20_a_drawn_loop_is_shown_where_it_was_drawn() {
        let e = Engine::new(false);
        let s = session(&e, 6, Some(vec![1.0, 0.98, 0.93]));
        let d = doc(&TURNED);
        let drawn = [[0.3, 0.3], [0.6, 0.35], [0.5, 0.6]];
        let got = e.local_points(s, &d, &drawn, 0.0, false).unwrap();
        let op = LocalOp::AddLoop {
            mask: None,
            cut: false,
            pts: got.points.iter().map(|p| [p.x, p.y]).collect(),
            aspect: got.aspect,
        };
        let with = local_edit(&d, op).unwrap().doc;
        let m = e.local_marks(s, &with, false).unwrap();
        let mark = &m.masks[0][0];
        assert_eq!((mark.handles.len(), mark.lines.len()), (1, 1));
        assert_eq!(mark.lines[0].len(), 4);
        for (got, want) in mark.lines[0].iter().zip(drawn.iter().cycle()) {
            let off =
                ((got[0] - want[0]) * f64::from(m.ow)).hypot((got[1] - want[1]) * f64::from(m.oh));
            assert!(off < 1.0, "{want:?} came back as {got:?}");
        }
    }

    /// S03-A69: brightness and hue are the ones the ranges read; none off the photo, no hue on grey.
    #[test]
    fn s03_a69_the_picker_reads_what_a_range_reads() {
        let e = Engine::new(false);
        let s = session(&e, 1, None);
        let d = doc(&[("exposure_ev", "2")]);
        let p = e
            .local_points(s, &d, &[[0.1, 0.5], [0.9, 0.5], [1.2, 0.5]], 0.0, false)
            .unwrap();
        let want = local::tone([0.2, 0.4, 0.8]);
        assert!((p.points[0].luma.unwrap() - f64::from(want.luma)).abs() < 1e-5);
        assert!((p.points[0].hue.unwrap() - f64::from(want.hue)).abs() < 1e-2);
        assert!(p.points[1].hue.is_some_and(|h| (h - 120.0).abs() < 1.0));
        assert!(p.points[2].luma.is_none() && p.points[2].hue.is_none() && p.points[2].x > 1.19);
        let grey = Linear {
            px: vec![[0.3; 3]; 100],
            w: 10,
            h: 10,
            orientation: 1,
            raw: false,
            knots: None,
            cam: None,
        };
        let g = e.open_linear(grey).unwrap();
        let p = e
            .local_points(g, &d, &[[0.5, 0.5]], 0.0, false)
            .unwrap()
            .points[0];
        assert!(p.luma.is_some() && p.hue.is_none());
        // Past the horizon of a perspective, and with nothing asked, still numbers.
        let steep = doc(&[("geometry.vertical", "100"), ("geometry.horizontal", "100")]);
        let far = [[-9.0, -9.0], [9.0, 9.0], [f64::MAX, 0.5]];
        let p = e.local_points(s, &steep, &far, 0.1, true).unwrap();
        assert!(
            p.r.is_finite()
                && p.points
                    .iter()
                    .all(|p| (-1.0..=2.0).contains(&p.x) && (-1.0..=2.0).contains(&p.y))
        );
        assert_eq!(e.local_points(s, &d, &[], 0.1, false).unwrap().r, 0.0);
    }

    /// S03-A70: new shapes sit where the photo is shown, whatever way the camera was held, and the lines are on it.
    #[test]
    fn s03_a70_new_masks_follow_the_shown_frame() {
        let e = Engine::new(false);
        for (orientation, sets) in [(1, &[][..]), (6, &[]), (6, &TURNED)] {
            let s = session(&e, orientation, None);
            let d = doc(sets);
            let handles = |kind| {
                let new = e.local_new(s, &d, kind).unwrap();
                let with = local_edit(&d, LocalOp::AddMask { new }).unwrap().doc;
                e.local_marks(s, &with, false).unwrap().masks[0][0].clone()
            };
            let near = |got: [f64; 2], want: [f64; 2], tol| {
                let far = (got[0] - want[0]).abs().max((got[1] - want[1]).abs());
                assert!(far < tol, "{orientation} {got:?} for {want:?}");
            };
            let m = handles(LocalKind::Linear);
            near(m.handles[0], [0.5, 0.0], 0.002);
            near(m.handles[1], [0.5, 0.5], 0.002);
            assert!(m.lines.iter().all(|l| l.len() == LINE));
            let m = handles(LocalKind::Radial);
            near(m.handles[0], [0.5, 0.5], 0.002);
            near(m.handles[1], [0.75, 0.5], 0.002);
            // The other axis is square to the first in the decoded frame, which a perspective bends a little; in a
            // mirrored photo it is its other end that points down.
            let down = m.handles[if sets.is_empty() { 2 } else { 4 }];
            near(
                down,
                [0.5, 0.75],
                if sets.is_empty() { 0.002 } else { 0.02 },
            );
            assert_eq!(m.lines.len(), 2);
            let [first, last] = [m.lines[0][0], m.lines[0][LINE - 1]];
            near(first, m.handles[1], 1e-3);
            near(last, first, 1e-3);
        }
        // Held upright, the blue third is the sky: the range starts below it, and only the sky button sets one.
        let s = session(&e, 6, None);
        let d = doc(&[]);
        let sky = e.local_new(s, &d, LocalKind::Sky).unwrap();
        let plain = e.local_new(s, &d, LocalKind::Linear).unwrap();
        assert_eq!(sky.parts, plain.parts);
        assert_eq!(plain.range, MaskRange::default());
        let l = f64::from(local::tone([0.2, 0.4, 0.8]).luma);
        let stops = sky.range.luma.unwrap();
        for (got, want) in stops.iter().zip([l - 0.3, l - 0.15, 1.0, 1.0]) {
            assert!((got - want).abs() < 1e-6, "{stops:?}");
        }
        assert!(sky.range.colour.is_none());
        let people = e.local_new(s, &d, LocalKind::People).unwrap();
        assert!(local::has_people(&people) && !people.is_active());
        let closed = SessionId(u64::MAX);
        assert_eq!(
            e.local_new(closed, &d, LocalKind::Sky).unwrap_err().code(),
            "E_PREVIEW_SESSION"
        );
        // Nothing is kept for these but the decode.
        assert_eq!(lock(&e.held).last().unwrap().1.bytes(), (W * H * 12) as u64);
    }
}
