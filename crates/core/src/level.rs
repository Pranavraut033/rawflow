// SPDX-License-Identifier: GPL-3.0-or-later
//! Straightening by lines drawn on the photo (S15 §3.5). One line sets `geometry.straighten` so that it is level or
//! upright, whichever is nearer. Two to four lines (Guided) set `vertical` and `horizontal` too.
//!
//! In the straightened picture's centred coordinates (−1..1) a line is `a·u + b·v + c = 0`. The keystone of
//! `geometry::Perspective` makes it `(a − c·kx)·u' + (b − c·ky)·v' + c = 0`. So level lines ask only for `kx`
//! (`horizontal`) and upright ones only for `ky` (`vertical`), each a small least-squares sum, and the angle is the one
//! value left to search.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{EditDoc, EditError};
use crate::geometry::{output_size, Geometry, Mapper, PERSPECTIVE_MAX_K};
use crate::retouch::{to_frac, to_px};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A line drawn on the shown photo, from (`x0`, `y0`) to (`x1`, `y1`) in fractions of the shown frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GuideLine {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// What the drawn lines make of the edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Levelled {
    /// The edit with the photo straightened; the edit as it was when `refused` is set. Nothing is stored.
    pub doc: EditDoc,
    /// The same lines, in the same order, in fractions of the frame `doc` shows. Send these back with a further line.
    pub lines: Vec<GuideLine>,
    /// Degrees by which the worst line is still off with the best values, also when refused.
    pub residual_deg: f64,
    /// Why nothing was changed, as a sentence to show.
    pub refused: Option<String>,
}

/// Guided gives up when a line would stay further off than this many degrees.
const MAX_RESIDUAL_DEG: f64 = 1.0;
/// Lines this close to straight are left as they are, so that asking twice gives the same edit.
const DONE_DEG: f64 = 0.01;
/// The shortest line, as a fraction of the frame's long side: a shorter one has no reliable angle.
const MIN_LENGTH: f64 = 0.02;
const MAX_TURN_DEG: f64 = 45.0;
/// Weighs a keystone against a line's error, squared radians: a hand is off by about 0.1°, a keystone is at most 0.3.
/// Lines close together would else ask for a huge keystone, and one level plus one upright line would leave it open.
const RIDGE: f64 = 3.4e-5;

/// A line in pixels, and whether it is to become upright (else level).
#[derive(Clone, Copy)]
struct Seg {
    p: (f64, f64),
    q: (f64, f64),
    upright: bool,
}

impl Seg {
    /// Degrees off level or upright, −90..90; NaN for a line with no length.
    fn off(&self) -> f64 {
        let (dx, dy) = (self.q.0 - self.p.0, self.q.1 - self.p.1);
        let t = if self.upright { -dx / dy } else { dy / dx };
        t.atan().to_degrees()
    }
}

/// The best keystone at one straighten angle, and how good it is.
struct Fit {
    cost: f64,
    kx: f64,
    ky: f64,
}

/// `segs` are centred on the unstraightened picture, `half` is half the straightened picture's size at `deg`, `keep` the
/// keystone for a direction that has no line (or, for a single line, for both).
fn fit(segs: &[Seg], deg: f64, half: (f64, f64), keep: (f64, f64), free: bool) -> Fit {
    let (s, c) = deg.to_radians().sin_cos();
    let at = |(x, y): (f64, f64)| ((c * x + s * y) / half.0, (c * y - s * x) / half.1);
    // Each line as `error = lean − reach·k`, about the tangent of its angle on the finished picture.
    let coef = |l: &Seg| {
        let ((u0, v0), (u1, v1)) = (at(l.p), at(l.q));
        (v0 - v1, u1 - u0, u0 * v1 - u1 * v0)
    };
    let solve = |upright: bool, keep: f64| {
        let (mut num, mut den, mut any) = (0.0, RIDGE, false);
        for l in segs.iter().filter(|l| l.upright == upright) {
            let (a, b, c) = coef(l);
            // `aspect` turns the error in −1..1 coordinates into one in pixels.
            let (lean, across, aspect) = if upright {
                (b, a, half.0 / half.1)
            } else {
                (a, b, half.1 / half.0)
            };
            let (r, reach) = (lean / across * aspect, c / across * aspect);
            num += r * reach;
            den += reach * reach;
            any = true;
        }
        if any && free {
            (num / den).clamp(-f64::from(PERSPECTIVE_MAX_K), f64::from(PERSPECTIVE_MAX_K))
        } else {
            keep
        }
    };
    let (kx, ky) = (solve(false, keep.0), solve(true, keep.1));
    let mut cost = if free {
        RIDGE * (kx * kx + ky * ky)
    } else {
        0.0
    };
    for l in segs {
        let (a, b, c) = coef(l);
        let (a, b) = ((a - c * kx) / half.0, (b - c * ky) / half.1);
        let off = if l.upright { b / a } else { a / b }.atan();
        cost += off * off;
    }
    Fit { cost, kx, ky }
}

fn arg(why: &str) -> EditError {
    EditError::Arg {
        name: "lines".to_string(),
        why: why.to_string(),
    }
}

/// `doc` with its straighten, and for two to four lines also vertical and horizontal, changed so that `lines` become
/// level or upright. `g` is `doc`'s geometry as shown (`uncropped` included), `full` the decoded size. The lens plays no
/// part: the lines are drawn on the corrected picture, and the geometry works on that one.
pub(crate) fn by_lines(
    doc: &EditDoc,
    g: &Geometry,
    orientation: u16,
    full: (usize, usize),
    lines: &[GuideLine],
) -> Result<Levelled, EditError> {
    if !(1..=4).contains(&lines.len()) {
        return Err(arg("draw one to four lines"));
    }
    let shown = output_size(g, orientation, full);
    let long = shown.0.max(shown.1) as f64;
    let at = |x, y| (f64::from(to_px(x, shown.0)), f64::from(to_px(y, shown.1)));
    let now = Mapper::new(g, orientation, None, full);
    let flat = Geometry {
        rotate: g.rotate,
        flip_h: g.flip_h,
        flip_v: g.flip_v,
        ..Geometry::default()
    };
    let turned = Mapper::new(&flat, orientation, None, full);
    let (tw, th) = output_size(&flat, orientation, full);
    let mut segs = Vec::new();
    let mut source = Vec::new();
    let mut off_now: f64 = 0.0;
    for l in lines {
        // A little outside is fine: a line of an earlier answer can reach over the new frame's edge.
        if ![l.x0, l.y0, l.x1, l.y1]
            .iter()
            .all(|v| (-2.0..=3.0).contains(v))
        {
            return Err(arg("a line's ends are fractions of the shown photo"));
        }
        let mut seg = Seg {
            p: at(l.x0, l.y0),
            q: at(l.x1, l.y1),
            upright: false,
        };
        let (dx, dy) = (seg.q.0 - seg.p.0, seg.q.1 - seg.p.1);
        if dx.hypot(dy) < MIN_LENGTH * long {
            return Err(arg("draw a longer line"));
        }
        seg.upright = dy.abs() > dx.abs();
        off_now = off_now.max(seg.off().abs());
        let ends = [seg.p, seg.q].map(|(x, y)| now.map(x as f32, y as f32));
        source.push((ends, seg.upright));
        let [p, q] = ends.map(|(x, y)| {
            let (x, y) = turned.map_forward(x, y);
            (
                f64::from(x) - tw as f64 / 2.0,
                f64::from(y) - th as f64 / 2.0,
            )
        });
        if ![p.0, p.1, q.0, q.1].iter().all(|v| v.is_finite()) {
            return Err(arg("draw the line on the photo"));
        }
        segs.push(Seg {
            p,
            q,
            upright: seg.upright,
        });
    }
    let as_it_was = |residual_deg: f64, refused: Option<String>| Levelled {
        doc: doc.clone(),
        lines: lines.to_vec(),
        residual_deg,
        refused,
    };
    if off_now <= DONE_DEG {
        return Ok(as_it_was(off_now, None));
    }

    let guided = segs.len() > 1;
    let k_of = |slider: f32| f64::from(slider / 100.0 * PERSPECTIVE_MAX_K);
    let keep = (k_of(g.horizontal), k_of(g.vertical));
    let try_at = |deg: f64| {
        let size = output_size(
            &Geometry {
                straighten: deg,
                ..flat
            },
            orientation,
            full,
        );
        fit(
            &segs,
            deg,
            (size.0 as f64 / 2.0, size.1 as f64 / 2.0),
            keep,
            guided,
        )
    };
    // Every half degree, then a golden-section search around the best.
    let cost = |deg: f64| try_at(deg).cost;
    let steps = (4.0 * MAX_TURN_DEG) as i32;
    let best = (0..=steps)
        .map(|i| f64::from(i) * 0.5 - MAX_TURN_DEG)
        .map(|deg| (deg, cost(deg)))
        .fold((0.0, f64::INFINITY), |a, b| if b.1 < a.1 { b } else { a })
        .0;
    let (mut lo, mut hi) = (
        (best - 0.5).max(-MAX_TURN_DEG),
        (best + 0.5).min(MAX_TURN_DEG),
    );
    const GOLD: f64 = 0.618_033_988_749_894_9;
    for _ in 0..40 {
        let (a, b) = (hi - GOLD * (hi - lo), lo + GOLD * (hi - lo));
        if cost(a) <= cost(b) {
            hi = b;
        } else {
            lo = a;
        }
    }
    let round = |v: f64, by: f64| (v * by).round() / by;
    let straighten = round((lo + hi) / 2.0, 10_000.0);
    let mut out = doc.clone();
    out.set_value("geometry.straighten", json!(straighten))?;
    let mut to = Geometry { straighten, ..*g };
    if guided {
        let k = try_at(straighten);
        let slider = |k: f64| round(k / f64::from(PERSPECTIVE_MAX_K) * 100.0, 100.0);
        let (v, h) = (slider(k.ky), slider(k.kx));
        out.set_value("geometry.vertical", json!(v))?;
        out.set_value("geometry.horizontal", json!(h))?;
        (to.vertical, to.horizontal) = (v as f32, h as f32);
    }

    // The answer is judged by the real map, not by the sums above.
    let then = Mapper::new(&to, orientation, None, full);
    let size = output_size(&to, orientation, full);
    let mut residual: f64 = 0.0;
    let mut moved = Vec::new();
    for (ends, upright) in source {
        let [p, q] = ends.map(|(x, y)| then.map_forward(x, y));
        let wide = |(x, y): (f32, f32)| (f64::from(x), f64::from(y));
        let (from, to) = (wide(p), wide(q));
        let off = Seg {
            p: from,
            q: to,
            upright,
        }
        .off()
        .abs();
        // `f64::max` would drop a NaN.
        residual = if off.is_nan() {
            90.0
        } else {
            residual.max(off)
        };
        moved.push(GuideLine {
            x0: to_frac(p.0, size.0),
            y0: to_frac(p.1, size.1),
            x1: to_frac(q.0, size.0),
            y1: to_frac(q.1, size.1),
        });
    }
    if residual > MAX_RESIDUAL_DEG {
        let why = if guided {
            format!("These lines cannot all be straight at once: one would stay {residual:.1}° off. Remove a line or draw it again.")
        } else {
            "The photo would have to turn by more than 45°. Rotate it first.".to_string()
        };
        return Ok(as_it_was(residual, Some(why)));
    }
    Ok(Levelled {
        doc: out.canonical(),
        lines: moved,
        residual_deg: residual,
        refused: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const FULL: (usize, usize) = (6000, 4000);

    fn doc_of(g: &Geometry) -> EditDoc {
        let mut d = EditDoc::default();
        for (k, v) in [
            ("straighten", json!(g.straighten)),
            ("vertical", json!(g.vertical)),
            ("horizontal", json!(g.horizontal)),
            ("crop", json!(g.crop)),
        ] {
            d.set_value(&format!("geometry.{k}"), v).unwrap();
        }
        d
    }

    fn num(d: &EditDoc, path: &str) -> f64 {
        d.get_value(path).and_then(|v| v.as_f64()).unwrap_or(0.0)
    }

    /// The lines that are straight at `want` (level at a height, upright at a place, both in fractions), as `g` shows them.
    fn drawn(want: &Geometry, g: &Geometry, o: u16, at: &[(bool, f64)]) -> Vec<GuideLine> {
        let (from, to) = (
            Mapper::new(want, o, None, FULL),
            Mapper::new(g, o, None, FULL),
        );
        let (fs, ts) = (output_size(want, o, FULL), output_size(g, o, FULL));
        let place = |x: f64, y: f64| {
            let (x, y) = from.map(to_px(x, fs.0), to_px(y, fs.1));
            let (x, y) = to.map_forward(x, y);
            (to_frac(x, ts.0), to_frac(y, ts.1))
        };
        at.iter()
            .map(|&(upright, t)| {
                let ((x0, y0), (x1, y1)) = if upright {
                    (place(t, 0.3), place(t, 0.7))
                } else {
                    (place(0.3, t), place(0.7, t))
                };
                GuideLine { x0, y0, x1, y1 }
            })
            .collect()
    }

    fn shown() -> [(Geometry, u16); 4] {
        let turned = Geometry {
            rotate: 90,
            flip_h: true,
            crop: [0.1, 0.15, 0.7, 0.65],
            straighten: 2.0,
            ..Geometry::default()
        };
        let uncropped = Geometry {
            uncropped: true,
            ..turned
        };
        let bent = Geometry {
            vertical: 35.0,
            horizontal: -20.0,
            ..turned
        };
        [
            (Geometry::default(), 1),
            (turned, 6),
            (uncropped, 1),
            (bent, 8),
        ]
    }

    #[test]
    fn s15_e14_one_line_turns_the_photo_and_nothing_else() {
        // Synthetic numbers first: a line falling to the right by 1 in 10 needs atan(0.1).
        let g = Geometry::default();
        let l = GuideLine {
            x0: 0.2,
            y0: 0.4,
            x1: 0.6,
            y1: 0.4 + 0.4 * 0.1 * 1.5,
        };
        let got = by_lines(&EditDoc::default(), &g, 1, FULL, &[l]).unwrap();
        let want = 0.1f64.atan().to_degrees();
        assert!((num(&got.doc, "geometry.straighten") - want).abs() < 1e-3);
        for (g, o) in shown() {
            for (upright, t) in [(false, 0.3), (true, 0.8)] {
                for deg in [-9.5, 0.4, 7.25] {
                    let want = Geometry {
                        straighten: g.straighten + deg,
                        ..g
                    };
                    let doc = doc_of(&g);
                    let lines = drawn(&want, &g, o, &[(upright, t)]);
                    let got = by_lines(&doc, &g, o, FULL, &lines).unwrap();
                    let s = num(&got.doc, "geometry.straighten");
                    assert!((s - want.straighten).abs() < 0.01, "{g:?} {deg}: {s}");
                    assert!(got.residual_deg < 0.01 && got.refused.is_none());
                    let mut same = got.doc.clone();
                    same.set_value("geometry.straighten", json!(g.straighten))
                        .unwrap();
                    assert_eq!(same.canonical(), doc.canonical());
                    // The line on the new photo is straight already: asking again changes nothing.
                    let g2 = Geometry { straighten: s, ..g };
                    let again = by_lines(&got.doc, &g2, o, FULL, &got.lines).unwrap();
                    assert_eq!(again.doc, got.doc);
                }
            }
        }
    }

    #[test]
    fn s15_e14_guided_finds_the_three_sliders() {
        let sets: [&[(bool, f64)]; 4] = [
            &[(true, 0.15), (true, 0.85)],
            &[(false, 0.2), (false, 0.9)],
            &[(true, 0.1), (true, 0.8), (false, 0.2)],
            &[(true, 0.15), (true, 0.9), (false, 0.1), (false, 0.8)],
        ];
        for (g, o) in shown() {
            for at in sets {
                let has = |u: bool| at.iter().any(|(up, _)| *up == u);
                let want = Geometry {
                    straighten: g.straighten - 4.0,
                    vertical: if has(true) { 30.0 } else { g.vertical },
                    horizontal: if has(false) { -25.0 } else { g.horizontal },
                    ..g
                };
                let lines = drawn(&want, &g, o, at);
                let got = by_lines(&doc_of(&g), &g, o, FULL, &lines).unwrap();
                let v = ["straighten", "vertical", "horizontal"]
                    .map(|k| num(&got.doc, &format!("geometry.{k}")));
                assert!(
                    (v[0] - want.straighten).abs() < 0.05
                        && (v[1] - f64::from(want.vertical)).abs() < 0.5
                        && (v[2] - f64::from(want.horizontal)).abs() < 0.5
                        && got.residual_deg < 0.05,
                    "{g:?} {at:?}: {v:?} for {want:?}, {} off",
                    got.residual_deg
                );
            }
        }
    }

    #[test]
    fn s15_guided_open_and_impossible_lines() {
        let g = Geometry::default();
        let doc = EditDoc::default();
        let line = |x0, y0, x1, y1| GuideLine { x0, y0, x1, y1 };
        let ask = |l: &[GuideLine]| by_lines(&doc, &g, 1, FULL, l);
        // A level and an upright line that are square to each other need the turn alone.
        let want = Geometry {
            straighten: 3.0,
            ..g
        };
        let got = ask(&drawn(&want, &g, 1, &[(false, 0.8), (true, 0.2)])).unwrap();
        assert!((num(&got.doc, "geometry.straighten") - 3.0).abs() < 0.01);
        assert!(num(&got.doc, "geometry.vertical").abs() < 0.1);
        // A slanted grid (a shear) and a keystone past the sliders' end.
        let shear = [
            line(0.2, 0.2, 0.3, 0.8),
            line(0.7, 0.2, 0.8, 0.8),
            line(0.2, 0.2, 0.8, 0.2),
            line(0.2, 0.8, 0.8, 0.8),
        ];
        let steep = [line(0.1, 0.1, 0.4, 0.9), line(0.9, 0.1, 0.6, 0.9)];
        for lines in [&shear[..], &steep[..]] {
            let got = ask(lines).unwrap();
            assert!(got.residual_deg > MAX_RESIDUAL_DEG);
            assert!(got.refused.unwrap().contains("cannot all be straight"));
            assert_eq!((got.doc, got.lines), (doc.clone(), lines.to_vec()));
        }
        // More than 45° away from the edit as it is.
        let tilted = Geometry {
            straighten: 40.0,
            ..g
        };
        let l = [line(0.3, 0.3, 0.7, 0.5)];
        let got = by_lines(&doc_of(&tilted), &tilted, 1, FULL, &l).unwrap();
        assert!(got.refused.unwrap().contains("45"));
        for bad in [
            &[][..],
            &[line(0.5, 0.5, 0.501, 0.5)],
            &[line(0.1, f64::NAN, 0.9, 0.5)],
            &[line(0.1, 0.1, 0.9, 0.5); 5],
        ] {
            assert_eq!(ask(bad).unwrap_err().code(), "E_ARG");
        }
    }
}
