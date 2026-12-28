// SPDX-License-Identifier: GPL-3.0-or-later
//! Masks (S02 §3.3c): each one becomes a grid of weights, 0..1, over the decoded frame, which every renderer samples.
//!
//! A grid depends on the photo and the mask's shapes and range only. What `range` and the people model see is the
//! decode as shot at the measured auto exposure, before retouch, sliders and preset, so none of those moves a mask.
//! How strongly a mask acts (`amount` × its sliders) is not in the grid.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{LocalAdjust, LocalMask, MaskLoop, MaskRange, MaskShape, MaskStroke, PartOp};
use crate::render::{luma, rgb_to_hsv, srgb_encode};
use crate::subject::{self, People};
use rayon::prelude::*;
use serde::Serialize;
use std::sync::Arc;

/// Cells on the long side of a grid; a smaller photo has one cell per pixel.
pub const GRID_LONG: usize = 1536;

/// The weights of one mask, rows top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

/// A mask that is drawn: its weights, and what it adds where they are 1, in the order of [`amounts`].
#[derive(Debug, Clone)]
pub struct Layer {
    pub grid: Arc<Grid>,
    pub add: [f32; 9],
}

/// Why a mask is left out of a picture, whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    /// The model it names is not here, is another one, or failed. No export or thumbnail is kept without the mask.
    NoModel,
    /// The model found nobody in this photo.
    NoPerson,
}

/// Mask number `mask` of the document (from 0) is not in the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub mask: usize,
    pub why: Skip,
}

#[derive(Debug, Default)]
pub struct Layers {
    pub on: Vec<Layer>,
    pub skipped: Vec<Skipped>,
    /// The weights of the mask asked for with `show`, whether it acts or not.
    pub shown: Option<Arc<Grid>>,
}

/// The mask acts and asks for the people model of this build.
pub fn needs_people(m: &LocalMask) -> bool {
    m.is_active() && has_people(m)
}

/// A part of the mask asks for the people model of this build.
pub(crate) fn has_people(m: &LocalMask) -> bool {
    m.parts.iter().any(|p| finds_people(&p.shape))
}

/// The mask acts, and names a model that is not here; `people`: the people model is.
pub fn lacks_model(m: &LocalMask, people: bool) -> bool {
    m.is_active()
        && m.parts.iter().any(|p| match &p.shape {
            s @ MaskShape::Subject { .. } => !(people && finds_people(s)),
            MaskShape::Sky { .. } => true, // no build has a sky model yet
            _ => false,
        })
}

fn finds_people(s: &MaskShape) -> bool {
    matches!(s, MaskShape::Subject { model } if model == subject::MODEL_ID)
}

/// `exposure_ev, contrast, highlights, shadows, whites, blacks, temp, tint, saturation` × `amount`.
fn amounts(a: &LocalAdjust, amount: f64) -> [f32; 9] {
    [
        a.exposure_ev,
        a.contrast,
        a.highlights,
        a.shadows,
        a.whites,
        a.blacks,
        a.temp,
        a.tint,
        a.saturation,
    ]
    .map(|v| (v * amount) as f32)
}

/// What the layers add at `(u, v)`, 0..1 of the full frame; `None` where no mask reaches.
pub(crate) fn totals(layers: &[Layer], u: f32, v: f32) -> Option<[f32; 9]> {
    let mut sum = None;
    for l in layers {
        let w = l.grid.at(u, v);
        if w > 0.0 {
            let s = sum.get_or_insert([0.0; 9]);
            for (s, a) in s.iter_mut().zip(l.add) {
                *s += w * a;
            }
        }
    }
    sum
}

/// The grids of the masks that act, on the full decode `px` (`w × h`, as shot, unretouched) with its measured auto
/// exposure `seen_ev` (0 for a non-RAW). `people` = `subject::find`'s answer, when a mask needs it.
pub fn layers(
    masks: &[LocalMask],
    px: &[[f32; 3]],
    w: usize,
    h: usize,
    seen_ev: f32,
    people: Option<&People>,
) -> Layers {
    Kept::default().layers(masks, None, (px, w, h), seen_ev, people)
}

/// What an open photo keeps between renders, so that a slider builds no grid and a changed shape builds one.
#[derive(Default)]
pub(crate) struct Kept {
    /// Per mask of the last list; only its parts, `invert` and `range` count.
    grids: Vec<(LocalMask, Arc<Grid>)>,
    /// Read by the ranges; dropped with the last one.
    tones: Option<Vec<Tone>>,
    /// `People::weights`, once the model answered.
    found: Option<Option<Vec<f32>>>,
    brushes: Vec<Painted>,
}

/// A brush with all but its newest stroke, so that a stroke being drawn, or the next one, paints on it.
#[derive(Default)]
struct Painted {
    strokes: Vec<MaskStroke>,
    px: Vec<f32>,
}

/// Brushes kept at once: one being painted, and one that takes away from the same mask.
const BRUSHES: usize = 2;

impl Kept {
    pub(crate) fn bytes(&self) -> u64 {
        let f = std::mem::size_of::<f32>();
        let grids: usize = self.grids.iter().map(|g| g.1.px.len() * f).sum();
        let brushes: usize = self.brushes.iter().map(|b| b.px.len() * f).sum();
        let tones = self
            .tones
            .as_ref()
            .map_or(0, |t| std::mem::size_of_val(t.as_slice()));
        let found = self
            .found
            .iter()
            .flatten()
            .map(|p| p.len() * f)
            .sum::<usize>();
        (grids + brushes + tones + found) as u64
    }

    /// `local::layers`, with the grid of mask `show` in `shown`, also when that mask does not act. Each of its
    /// calls gets the same decode.
    pub(crate) fn layers(
        &mut self,
        masks: &[LocalMask],
        show: Option<usize>,
        (px, w, h): (&[[f32; 3]], usize, usize),
        seen_ev: f32,
        people: Option<&People>,
    ) -> Layers {
        let same = |a: &LocalMask, b: &LocalMask| {
            a.invert == b.invert && a.range == b.range && a.parts == b.parts
        };
        self.grids.retain(|(k, _)| masks.iter().any(|m| same(k, m)));
        let ranged = |m: &LocalMask| m.range != MaskRange::default();
        if !masks.iter().any(ranged) {
            self.tones = None;
        }
        let brushed = |m: &LocalMask| {
            m.parts
                .iter()
                .any(|p| matches!(p.shape, MaskShape::Brush { .. }))
        };
        if !masks.iter().any(brushed) {
            self.brushes.clear();
        }
        let mut out = Layers::default();
        let mut wanted: Vec<(usize, &LocalMask)> = masks
            .iter()
            .enumerate()
            .filter(|(i, m)| m.is_active() || show == Some(*i))
            .collect();
        if wanted.is_empty() || w == 0 || h == 0 {
            return out;
        }
        // Sums of f32 depend on their order; with one of its own, the order of the list changes no bit.
        wanted.sort_by_cached_key(|(_, m)| serde_json::to_string(m).unwrap_or_default());
        if let (None, Some(p)) = (&self.found, people) {
            if wanted.iter().any(|(_, m)| has_people(m)) {
                self.found = Some(p.weights());
            }
        }
        for (mask, m) in wanted {
            let kept = self.grids.iter().find(|(k, _)| same(k, m));
            let g = match kept.map(|(_, g)| g.clone()) {
                Some(g) => g,
                None => {
                    if ranged(m) && self.tones.is_none() {
                        self.tones = Some(tones(px, w, h, seen_ev));
                    }
                    let found = match &self.found {
                        None => Err(Skip::NoModel),
                        Some(None) => Err(Skip::NoPerson),
                        Some(Some(p)) => Ok(p.as_slice()),
                    };
                    match grid(m, w, h, self.tones.as_deref(), found, &mut self.brushes) {
                        Ok(g) => {
                            let g = Arc::new(g);
                            self.grids.push((m.clone(), g.clone()));
                            g
                        }
                        Err(why) => {
                            out.skipped.push(Skipped { mask, why });
                            continue;
                        }
                    }
                }
            };
            if show == Some(mask) {
                out.shown = Some(g.clone());
            }
            if m.is_active() {
                out.on.push(Layer {
                    grid: g,
                    add: amounts(&m.adjust, m.amount),
                });
            }
        }
        out.skipped.sort_by_key(|s| s.mask);
        out
    }
}

/// Grid size for a `w × h` frame, of the same shape.
pub fn grid_size(w: usize, h: usize) -> (usize, usize) {
    let long = w.max(h).max(1);
    let n = long.min(GRID_LONG);
    let side = |v: usize| ((v * n + long / 2) / long).max(1);
    (side(w), side(h))
}

/// The weights of one mask for a `w × h` frame: its parts in order, then its `invert`. The range narrows each part that
/// adds, but not a brush or lasso put on other shapes: what is marked by hand there counts as marked. `tones` = [`tones`] (only
/// read by a range), `people` = the weights of the people found, `brushes` = what earlier calls painted.
fn grid(
    m: &LocalMask,
    w: usize,
    h: usize,
    tones: Option<&[Tone]>,
    people: Result<&[f32], Skip>,
    brushes: &mut Vec<Painted>,
) -> Result<Grid, Skip> {
    let (gw, gh) = grid_size(w, h);
    let mut out = vec![0f32; gw * gh];
    for (i, p) in m.parts.iter().enumerate() {
        let mut one = match &p.shape {
            MaskShape::Subject { .. } if finds_people(&p.shape) => {
                let found = people?;
                each(gw, gh, |u, v| subject::sample(found, u, v))
            }
            MaskShape::Subject { .. } | MaskShape::Sky { .. } => return Err(Skip::NoModel),
            MaskShape::Brush { strokes } => painted(strokes, (w, h), (gw, gh), brushes),
            MaskShape::Lasso { loops } => enclosed(loops, gw, gh),
            s => shape(s, w, h, gw, gh),
        };
        if p.invert {
            one.par_iter_mut().for_each(|s| *s = 1.0 - *s);
        }
        let by_hand = matches!(p.shape, MaskShape::Brush { .. } | MaskShape::Lasso { .. });
        if m.range != MaskRange::default() && p.op == PartOp::Add && !(i > 0 && by_hand) {
            one.par_iter_mut()
                .zip(tones.unwrap_or_default())
                .for_each(|(s, t)| *s *= in_range(&m.range, t));
        }
        out.par_iter_mut().zip(&one).for_each(|(o, s)| {
            *o = match p.op {
                PartOp::Add => o.max(*s),
                PartOp::Subtract => *o * (1.0 - s),
            };
        });
    }
    if m.invert {
        out.par_iter_mut().for_each(|o| *o = 1.0 - *o);
    }
    Ok(Grid {
        w: gw,
        h: gh,
        px: out,
    })
}

impl Grid {
    /// The weight at `(u, v)`, 0..1 of the frame: bilinear between cell centres, edges clamped.
    pub fn at(&self, u: f32, v: f32) -> f32 {
        let (w, h) = (self.w as f32, self.h as f32);
        let x = (u * w - 0.5).clamp(0.0, w - 1.0);
        let y = (v * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let g = |xx: usize, yy: usize| self.px.get(yy * self.w + xx).copied().unwrap_or(0.0);
        let mix = |p: f32, q: f32, t: f32| p + (q - p) * t;
        mix(
            mix(g(x0, y0), g(x1, y0), fx),
            mix(g(x0, y1), g(x1, y1), fx),
            fy,
        )
    }
}

/// `f(u, v)` at every cell centre, 0..1 of the frame.
fn each(gw: usize, gh: usize, f: impl Fn(f32, f32) -> f32 + Sync) -> Vec<f32> {
    let mut out = vec![0f32; gw * gh];
    out.par_chunks_mut(gw).enumerate().for_each(|(y, row)| {
        let v = (y as f32 + 0.5) / gh as f32;
        for (x, o) in row.iter_mut().enumerate() {
            *o = f((x as f32 + 0.5) / gw as f32, v);
        }
    });
    out
}

/// 1 at `t` = 0 and before, 0 from 1 on, with a smooth way down.
fn falloff(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// `falloff` over the outer `soft` share of a radius; `r` = distance ÷ radius.
fn edge(r: f32, soft: f32) -> f32 {
    if r >= 1.0 {
        0.0
    } else {
        falloff((r - (1.0 - soft)) / soft)
    }
}

/// A gradient or an ellipse, worked out in decoded pixels.
fn shape(s: &MaskShape, w: usize, h: usize, gw: usize, gh: usize) -> Vec<f32> {
    let (fw, fh) = (w as f32, h as f32);
    let cell = fw / gw as f32;
    match *s {
        MaskShape::Linear { x0, y0, x1, y1 } => {
            let (ax, ay) = (x0 as f32 * fw, y0 as f32 * fh);
            let (dx, dy) = (x1 as f32 * fw - ax, y1 as f32 * fh - ay);
            let len2 = (dx * dx + dy * dy).max(f32::MIN_POSITIVE);
            each(gw, gh, |u, v| {
                falloff(((u * fw - ax) * dx + (v * fh - ay) * dy) / len2)
            })
        }
        MaskShape::Radial {
            x,
            y,
            rx,
            ry,
            angle,
            feather,
        } => {
            let (cx, cy) = (x as f32 * fw, y as f32 * fh);
            let (rx, ry) = (rx as f32 * fw, ry as f32 * fw);
            let (sin, cos) = (angle as f32).to_radians().sin_cos();
            // At least one cell wide, so a hard edge has no steps.
            let soft = (feather as f32).max(cell / rx.min(ry)).min(1.0);
            each(gw, gh, |u, v| {
                let (dx, dy) = (u * fw - cx, v * fh - cy);
                let (a, b) = ((dx * cos + dy * sin) / rx, (dy * cos - dx * sin) / ry);
                edge((a * a + b * b).sqrt(), soft)
            })
        }
        _ => vec![0.0; gw * gh],
    }
}

/// A stroke in decoded pixels.
struct Path {
    r: f32,
    soft: f32,
    erase: bool,
    pts: Vec<[f32; 2]>,
    /// Smallest and largest x and y the stroke reaches.
    x: [f32; 2],
    y: [f32; 2],
}

/// The weights of a brush, painted on what `kept` has of it.
fn painted(
    strokes: &[MaskStroke],
    frame: (usize, usize),
    cells: (usize, usize),
    kept: &mut Vec<Painted>,
) -> Vec<f32> {
    let Some((last, first)) = strokes.split_last() else {
        return vec![0.0; cells.0 * cells.1];
    };
    let mut base = match kept.iter().position(|b| strokes.starts_with(&b.strokes)) {
        Some(i) => kept.remove(i),
        None => Painted {
            strokes: Vec::new(),
            px: vec![0.0; cells.0 * cells.1],
        },
    };
    if let Some(more) = first.get(base.strokes.len()..).filter(|m| !m.is_empty()) {
        brush(&mut base.px, more, frame, cells);
        base.strokes.extend_from_slice(more);
    }
    let mut out = base.px.clone();
    // The newest stroke was just taken back when the kept ones are all there is.
    if base.strokes.len() < strokes.len() {
        brush(&mut out, std::slice::from_ref(last), frame, cells);
    }
    if !base.strokes.is_empty() {
        if kept.len() >= BRUSHES {
            kept.remove(0);
        }
        kept.push(base);
    }
    out
}

/// Strokes in order onto `out`, each at its largest weight along its line: painting keeps the larger weight, erasing
/// takes away.
fn brush(
    out: &mut [f32],
    strokes: &[MaskStroke],
    (w, h): (usize, usize),
    (gw, gh): (usize, usize),
) {
    let (fw, fh) = (w as f32, h as f32);
    let (cw, ch) = (fw / gw as f32, fh / gh as f32);
    let top = f32::from(crate::edit::local::STROKE_GRID);
    let paths: Vec<Path> = strokes
        .iter()
        .map(|s| {
            let r = s.r as f32 * fw;
            let pts: Vec<[f32; 2]> = s
                .pts
                .chunks_exact(2)
                .filter_map(|c| match c {
                    [x, y] => Some([f32::from(*x) / top * fw, f32::from(*y) / top * fh]),
                    _ => None,
                })
                .collect();
            let reach = |v: &dyn Fn(&[f32; 2]) -> f32| {
                pts.iter()
                    .map(v)
                    .fold([f32::MAX, f32::MIN], |[a, b], v| [a.min(v), b.max(v)])
            };
            let ([x0, x1], [y0, y1]) = (reach(&|p| p[0]), reach(&|p| p[1]));
            Path {
                r,
                // At least one cell wide, so a hard edge has no steps.
                soft: (s.soft as f32).max(cw / r).min(1.0),
                erase: s.erase,
                x: [x0 - r, x1 + r],
                y: [y0 - r, y1 + r],
                pts,
            }
        })
        .collect();
    out.par_chunks_mut(gw).enumerate().for_each_init(
        || vec![0f32; gw],
        |near, (gy, row)| {
            let y = (gy as f32 + 0.5) * ch;
            // Cells whose centre may lie in `x0..x1` (a cast of a negative number gives 0).
            let span = |x0: f32, x1: f32| {
                let (a, b) = ((x0 / cw) as usize, (x1 / cw) as usize + 1);
                a.min(gw)..b.min(gw)
            };
            for p in &paths {
                if y < p.y[0] || y > p.y[1] {
                    continue;
                }
                let all = span(p.x[0], p.x[1]);
                if let Some(n) = near.get_mut(all.clone()) {
                    n.fill(f32::MAX);
                }
                // One point is a segment of length 0.
                let one = match p.pts.as_slice() {
                    [a] => Some((*a, *a)),
                    _ => None,
                };
                let lines = p.pts.windows(2).filter_map(|s| match s {
                    [a, b] => Some((*a, *b)),
                    _ => None,
                });
                for ([ax, ay], [bx, by]) in one.into_iter().chain(lines) {
                    if y < ay.min(by) - p.r || y > ay.max(by) + p.r {
                        continue;
                    }
                    let (dx, dy, ey) = (bx - ax, by - ay, y - ay);
                    let inv = 1.0 / (dx * dx + dy * dy).max(f32::MIN_POSITIVE);
                    let part = span(ax.min(bx) - p.r, ax.max(bx) + p.r);
                    let from = part.start;
                    for (i, n) in near
                        .get_mut(part)
                        .unwrap_or_default()
                        .iter_mut()
                        .enumerate()
                    {
                        let ex = ((from + i) as f32 + 0.5) * cw - ax;
                        let t = ((ex * dx + ey * dy) * inv).clamp(0.0, 1.0);
                        let (qx, qy) = (ex - t * dx, ey - t * dy);
                        *n = n.min(qx * qx + qy * qy);
                    }
                }
                let cells = row.get_mut(all.clone()).unwrap_or_default().iter_mut();
                for (o, n) in cells.zip(near.get(all).unwrap_or_default()) {
                    if *n < p.r * p.r {
                        let s = edge(n.sqrt() / p.r, p.soft);
                        *o = if p.erase { *o * (1.0 - s) } else { o.max(s) };
                    }
                }
            }
        },
    );
}

/// Lines per cell row that a loop's edge is worked out on; along a line it is exact.
const LINES: usize = 8;

/// The weights of a lasso: each loop's share of every cell, in order. Inside is where the line winds round at all, so a
/// line that crosses itself has no hole.
fn enclosed(loops: &[MaskLoop], gw: usize, gh: usize) -> Vec<f32> {
    let top = f32::from(crate::edit::local::STROKE_GRID);
    let paths: Vec<Vec<[f32; 2]>> = loops
        .iter()
        .map(|l| {
            let places = l.pts.chunks_exact(2).filter_map(|c| match c {
                [x, y] => Some([
                    f32::from(*x) / top * gw as f32,
                    f32::from(*y) / top * gh as f32,
                ]),
                _ => None,
            });
            places.collect()
        })
        .collect();
    let mut out = vec![0f32; gw * gh];
    out.par_chunks_mut(gw).enumerate().for_each_init(
        || (vec![0f32; gw], Vec::new()),
        |(share, hits), (gy, row)| {
            for (path, l) in paths.iter().zip(loops) {
                share.fill(0.0);
                for k in 0..LINES {
                    let y = gy as f32 + (k as f32 + 0.5) / LINES as f32;
                    hits.clear();
                    let next = path.iter().cycle().skip(1);
                    hits.extend(path.iter().zip(next).filter_map(|([ax, ay], [bx, by])| {
                        let down = *ay <= y;
                        (down != (*by <= y)).then(|| {
                            let x = ax + (y - ay) / (by - ay) * (bx - ax);
                            (x, if down { 1 } else { -1 })
                        })
                    }));
                    hits.sort_by(|a: &(f32, i32), b| a.0.total_cmp(&b.0));
                    let (mut wound, mut from) = (0, 0.0);
                    for (x, turn) in hits.iter() {
                        if wound == 0 {
                            from = *x;
                        }
                        wound += turn;
                        if wound == 0 {
                            let cells = (from as usize).min(gw)..(x.ceil() as usize).min(gw);
                            let first = cells.start;
                            let part = share.get_mut(cells).unwrap_or_default();
                            for (i, s) in part.iter_mut().enumerate() {
                                let left = (first + i) as f32;
                                *s += (x.min(left + 1.0) - from.max(left)) / LINES as f32;
                            }
                        }
                    }
                }
                for (o, s) in row.iter_mut().zip(share.iter()) {
                    *o = if l.cut {
                        *o * (1.0 - s).max(0.0)
                    } else {
                        o.max(s.min(1.0))
                    };
                }
            }
        },
    );
    out
}

/// What a range reads of a cell: brightness 0..1, hue 0..360, saturation 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub luma: f32,
    pub hue: f32,
    pub sat: f32,
}

impl Tone {
    /// 0 for grey, which has no colour (the hue of a nearly grey cell is noise), to 1.
    pub(crate) fn coloured(&self) -> f32 {
        1.0 - falloff((self.sat - 0.05) / 0.10)
    }
}

/// The [`Tone`] of every cell: the average of its pixels as shot, at the measured auto exposure `seen_ev`.
pub fn tones(px: &[[f32; 3]], w: usize, h: usize, seen_ev: f32) -> Vec<Tone> {
    let ((gw, gh), gain) = (grid_size(w, h), seen_ev.exp2());
    (0..gw * gh)
        .into_par_iter()
        .map(|i| cell(px, (w, h), (gw, gh), gain, (i % gw, i / gw)))
        .collect()
}

/// What a range sees at `(x, y)`, 0..1 of the decoded frame; `None` off the photo.
pub(crate) fn tone_at(
    px: &[[f32; 3]],
    w: usize,
    h: usize,
    seen_ev: f32,
    x: f64,
    y: f64,
) -> Option<Tone> {
    if !((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)) {
        return None;
    }
    let (gw, gh) = grid_size(w, h);
    let i = |f: f64, n: usize| ((f * n as f64) as usize).min(n - 1);
    Some(cell(
        px,
        (w, h),
        (gw, gh),
        seen_ev.exp2(),
        (i(x, gw), i(y, gh)),
    ))
}

fn cell(
    px: &[[f32; 3]],
    (w, h): (usize, usize),
    (gw, gh): (usize, usize),
    gain: f32,
    (gx, gy): (usize, usize),
) -> Tone {
    let (x0, x1) = (gx * w / gw, (gx + 1) * w / gw);
    let (mut s, mut n) = ([0f32; 3], 0f32);
    for y in gy * h / gh..(gy + 1) * h / gh {
        for c in px.get(y * w + x0..y * w + x1).unwrap_or_default() {
            for (a, v) in s.iter_mut().zip(c) {
                *a += v.max(0.0);
            }
            n += 1.0;
        }
    }
    tone(s.map(|v| v * gain / n.max(1.0)))
}

/// The [`Tone`] of a scene-linear colour; the hue is the one of the HSL sliders.
pub fn tone(c: [f32; 3]) -> Tone {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let (hue, sat, _) = if mx > 1e-6 && mx > mn {
        rgb_to_hsv(c, mx, mn)
    } else {
        (0.0, 0.0, mx)
    };
    Tone {
        luma: srgb_encode(luma(&c).clamp(0.0, 1.0)),
        hue,
        sat,
    }
}

/// How much of the range `r` a cell is in, 0..1.
fn in_range(r: &MaskRange, t: &Tone) -> f32 {
    let mut w = 1.0;
    if let Some(stops) = r.luma {
        let ([a, b, c, d], v) = (stops.map(|s| s as f32), t.luma);
        w = if v < b {
            falloff((b - v) / (b - a).max(f32::MIN_POSITIVE))
        } else if v > c {
            falloff((v - c) / (d - c).max(f32::MIN_POSITIVE))
        } else {
            1.0
        };
    }
    if let Some(c) = &r.colour {
        let off = (t.hue - c.hue as f32).rem_euclid(360.0);
        let off = off.min(360.0 - off) - c.width as f32;
        if off > 0.0 {
            w *= falloff(off / (c.soft as f32).max(f32::MIN_POSITIVE));
        }
        w *= t.coloured();
    }
    w
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::edit::{HueRange, MaskPart};

    fn mask(shapes: Vec<(PartOp, bool, MaskShape)>) -> LocalMask {
        LocalMask {
            parts: shapes
                .into_iter()
                .map(|(op, invert, shape)| MaskPart { op, invert, shape })
                .collect(),
            invert: false,
            off: false,
            amount: 1.0,
            range: MaskRange::default(),
            adjust: LocalAdjust {
                exposure_ev: 1.0,
                ..Default::default()
            },
        }
    }

    fn of(m: &LocalMask, w: usize, h: usize) -> Grid {
        grid(m, w, h, None, Err(Skip::NoModel), &mut Vec::new()).unwrap()
    }

    fn add(s: MaskShape) -> LocalMask {
        mask(vec![(PartOp::Add, false, s)])
    }

    fn people(raw_max: f32) -> People {
        let n = subject::REFINED;
        People {
            px: (0..n * n)
                .map(|i| f32::from(u8::from(i % n < n / 2)))
                .collect(),
            guide: vec![0.5; n * n],
            raw_max,
        }
    }

    #[test]
    fn s15_e20_a_lasso_covers_what_its_loops_go_round() {
        let square = |cut: bool, a: u16, b: u16| MaskLoop {
            cut,
            pts: vec![a, a, b, a, b, b, a, b],
        };
        let grid = |loops: Vec<MaskLoop>| {
            let m = add(MaskShape::Lasso { loops });
            grid(&m, 400, 200, None, Err(Skip::NoModel), &mut Vec::new()).unwrap()
        };
        let g = grid(vec![square(false, 1024, 3072)]);
        // Half of each side: a quarter of the photo, to the edge's own precision.
        let mean = |g: &Grid| g.px.iter().sum::<f32>() / g.px.len() as f32;
        assert!((mean(&g) - 0.25).abs() < 0.001, "{}", mean(&g));
        assert_eq!(
            (g.at(0.5, 0.5), g.at(0.2, 0.5), g.at(0.5, 0.8)),
            (1.0, 0.0, 0.0)
        );
        let cut = grid(vec![square(false, 1024, 3072), square(true, 1536, 2560)]);
        assert_eq!((cut.at(0.5, 0.5), cut.at(0.3, 0.5)), (0.0, 1.0));
        // In order: what is added after a cut stays.
        let back = grid(vec![
            square(false, 1024, 3072),
            square(true, 1536, 2560),
            square(false, 1900, 2200),
        ]);
        assert_eq!(back.at(0.5, 0.5), 1.0);
        // A line that goes round twice, and one along the photo's edges, have no hole and no rim.
        let twice = MaskLoop {
            cut: false,
            pts: [0, 0, 4095, 0, 4095, 4095, 0, 4095].repeat(2),
        };
        assert!(grid(vec![twice]).px.iter().all(|v| *v > 0.999));
    }

    fn subject(model: &str) -> MaskShape {
        MaskShape::Subject {
            model: model.into(),
        }
    }

    /// S02-A69: where each shape is full and where it ends, on a frame twice as wide as high.
    #[test]
    fn s02_a69_shapes_are_where_the_document_says() {
        assert_eq!(grid_size(6000, 4000), (1536, 1024));
        assert_eq!(grid_size(4000, 6000), (1024, 1536));
        assert_eq!(grid_size(200, 100), (200, 100));
        assert_eq!(grid_size(9000, 1), (1536, 1));
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} is not {b}");

        // A slanted gradient has its middle on the line at right angles to it, in pixels.
        let g = of(
            &add(MaskShape::Linear {
                x0: 0.25,
                y0: 0.0,
                x1: 0.75,
                y1: 1.0,
            }),
            4000,
            2000,
        );
        near(g.at(0.5, 0.5), 0.5);
        near(g.at(0.625, 0.25), 0.5);
        assert_eq!((g.at(0.1, 0.1), g.at(0.9, 0.9)), (1.0, 0.0));

        // Radii are shares of the width; 90 degrees swaps the two.
        let oval = |angle: f64, feather: f64| {
            of(
                &add(MaskShape::Radial {
                    x: 0.5,
                    y: 0.5,
                    rx: 0.2,
                    ry: 0.1,
                    angle,
                    feather,
                }),
                4000,
                2000,
            )
        };
        let g = oval(0.0, 0.0);
        assert_eq!((g.at(0.69, 0.5), g.at(0.71, 0.5)), (1.0, 0.0));
        assert_eq!((g.at(0.5, 0.69), g.at(0.5, 0.71)), (1.0, 0.0));
        let g = oval(90.0, 0.0);
        assert_eq!((g.at(0.61, 0.5), g.at(0.5, 0.88)), (0.0, 1.0));
        let g = oval(30.0, 0.0); // clockwise: the long axis points down to the right
        assert_eq!((g.at(0.65, 0.65), g.at(0.65, 0.35)), (1.0, 0.0));
        near(oval(0.0, 0.5).at(0.65, 0.5), 0.5);

        // A dot, a line, and an erased part of it.
        let stroke = |erase: bool, pts: &[u16]| MaskStroke {
            r: 0.05,
            soft: 0.0,
            erase,
            pts: pts.to_vec(),
        };
        let g = of(
            &add(MaskShape::Brush {
                strokes: vec![
                    stroke(false, &[0, 2048, 4095, 2048]),
                    stroke(true, &[2048, 2048]),
                    stroke(false, &[2048, 409]),
                ],
            }),
            4000,
            2000,
        );
        assert_eq!((g.at(0.2, 0.5), g.at(0.2, 0.59)), (1.0, 1.0));
        assert_eq!((g.at(0.2, 0.62), g.at(0.5, 0.5)), (0.0, 0.0));
        assert_eq!((g.at(0.5, 0.1), g.at(0.5, 0.3)), (1.0, 0.0));
        assert!(g.px.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    /// S02-A70: parts in order with their own `invert`, the range on what they add, the mask's `invert` last.
    #[test]
    fn s02_a70_parts_invert_and_range() {
        let disc = |x: f64| MaskShape::Radial {
            x,
            y: 0.5,
            rx: 0.2,
            ry: 0.2,
            angle: 0.0,
            feather: 0.0,
        };
        let mut m = mask(vec![
            (PartOp::Add, false, disc(0.4)),
            (PartOp::Subtract, false, disc(0.6)),
        ]);
        let at = |m: &LocalMask, u: f32| of(m, 400, 400).at(u, 0.5);
        assert_eq!([0.3, 0.5, 0.7, 0.95].map(|u| at(&m, u)), [1., 0., 0., 0.]);
        m.invert = true;
        assert_eq!([0.3, 0.5, 0.7, 0.95].map(|u| at(&m, u)), [0., 1., 1., 1.]);
        m.invert = false;
        m.parts[1].invert = true;
        assert_eq!([0.3, 0.5, 0.7, 0.95].map(|u| at(&m, u)), [0., 1., 0., 0.]);

        // A disc that keeps to the bright left half, at a bright and a dark place in it and one of each beside it.
        let halves = |m: &LocalMask| {
            let px: Vec<_> = (0..400 * 400)
                .map(|i| [if i % 400 < 200 { 0.8f32 } else { 0.01 }; 3])
                .collect();
            let g = layers(std::slice::from_ref(m), &px, 400, 400, 0.0, None);
            [0.4, 0.6, 0.1, 0.9].map(|u| g.on[0].grid.at(u, 0.5))
        };
        let mut m = mask(vec![(PartOp::Add, false, disc(0.5))]);
        m.range.luma = Some([0.4, 0.5, 1.0, 1.0]);
        assert_eq!(halves(&m), [1., 0., 0., 0.]);
        m.invert = true;
        assert_eq!(halves(&m), [0., 1., 1., 1.], "everything but the area");
        m.invert = false;
        let dot = |x: u16| MaskShape::Brush {
            strokes: vec![MaskStroke {
                r: 0.05,
                soft: 0.0,
                erase: false,
                pts: vec![x, 2048],
            }],
        };
        let part = |op, shape| MaskPart {
            op,
            invert: false,
            shape,
        };
        m.parts.push(part(PartOp::Add, dot(2457)));
        assert_eq!(halves(&m), [1., 1., 0., 0.], "painted on the dark");
        m.parts.push(part(PartOp::Subtract, dot(2457)));
        assert_eq!(halves(&m), [1., 0., 0., 0.]);
        // A mask that is one brush keeps to its range.
        m.parts = vec![part(PartOp::Add, dot(2457))];
        assert_eq!(halves(&m), [0.; 4]);

        let r = |luma, colour| MaskRange { luma, colour };
        let grey = |l: f32| Tone {
            luma: l,
            hue: 0.0,
            sat: 0.0,
        };
        let l = r(Some([0.2, 0.4, 0.6, 0.8]), None);
        let got = [0.0, 0.2, 0.3, 0.4, 0.6, 0.7, 0.8, 1.0].map(|v| in_range(&l, &grey(v)));
        for (a, b) in got.iter().zip([0.0, 0.0, 0.5, 1.0, 1.0, 0.5, 0.0, 0.0]) {
            assert!((a - b).abs() < 1e-5, "{got:?}");
        }
        // Stops at the ends of the scale keep black and white in, and stops on top of each other are hard edges.
        assert_eq!(
            in_range(&r(Some([0.6, 0.8, 1.0, 1.0]), None), &grey(1.0)),
            1.0
        );
        assert_eq!(
            in_range(&r(Some([0.0, 0.0, 0.5, 0.5]), None), &grey(0.0)),
            1.0
        );
        assert_eq!(
            in_range(&r(Some([0.0, 0.0, 0.5, 0.5]), None), &grey(0.51)),
            0.0
        );
        let red = r(
            None,
            Some(HueRange {
                hue: 350.0,
                width: 20.0,
                soft: 20.0,
            }),
        );
        let hue = |hue: f32, sat: f32| {
            in_range(
                &red,
                &Tone {
                    luma: 0.5,
                    hue,
                    sat,
                },
            )
        };
        assert_eq!(
            [hue(5.0, 1.0), hue(331.0, 1.0), hue(35.0, 1.0)],
            [1., 1., 0.]
        );
        assert!((hue(20.0, 1.0) - 0.5).abs() < 1e-5);
        assert_eq!((hue(350.0, 0.04), hue(350.0, 0.2)), (0.0, 1.0));
    }

    /// S02-A71: a mask that cannot be found is left out whole and reported by its place in the list, also when it is
    /// inverted or only a part of it needs the model; one that does not act is neither drawn nor reported.
    #[test]
    fn s02_a71_a_mask_without_its_model_or_a_person_is_skipped() {
        let px = vec![[0.18; 3]; 64 * 32];
        let plain = add(MaskShape::Linear {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 0.0,
        });
        let mut inverted = add(subject(subject::MODEL_ID));
        inverted.invert = true;
        let mut part = plain.clone();
        part.parts.push(MaskPart {
            op: PartOp::Subtract,
            invert: false,
            shape: subject(subject::MODEL_ID),
        });
        let other = add(subject("another-model"));
        let sky = add(MaskShape::Sky {
            model: subject::MODEL_ID.into(),
        });
        let mut off = inverted.clone();
        off.off = true;
        let mut still = inverted.clone();
        still.adjust = LocalAdjust::default();
        let all = [off, inverted, plain, part, other, sky, still];
        let run = |p: Option<&People>| {
            let l = layers(&all, &px, 64, 32, 0.0, p);
            let why: Vec<_> = l.skipped.iter().map(|s| (s.mask, s.why)).collect();
            (l.on.len(), why)
        };
        use Skip::{NoModel, NoPerson};
        assert_eq!(
            run(None),
            (
                1,
                vec![(1, NoModel), (3, NoModel), (4, NoModel), (5, NoModel)]
            )
        );
        assert_eq!(
            run(Some(&people(subject::FOUND_MIN - 0.01))),
            (
                1,
                vec![(1, NoPerson), (3, NoPerson), (4, NoModel), (5, NoModel)]
            )
        );
        assert_eq!(
            run(Some(&people(0.99))),
            (3, vec![(4, NoModel), (5, NoModel)])
        );
        let lacks = |have| all.each_ref().map(|m| lacks_model(m, have));
        assert_eq!(lacks(true), [false, false, false, false, true, true, false]);
        assert_eq!(lacks(false), [false, true, false, true, true, true, false]);
        // The person is where the model put them.
        let l = layers(
            &[add(subject(subject::MODEL_ID))],
            &px,
            64,
            32,
            0.0,
            Some(&people(0.99)),
        );
        let g = &l.on[0].grid;
        assert!(g.at(0.2, 0.5) > 0.95 && g.at(0.8, 0.5) < 0.05);
    }

    /// S03-A60: strokes added, grown, taken back, erased and swapped one render after the other give the bits of a
    /// fresh grid, and only a changed shape or range makes a new one.
    #[test]
    fn s03_a60_kept_grids_equal_fresh_ones() {
        let (w, h) = (400, 200);
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| [(i % w) as f32 / 400.0; 3]).collect();
        let stroke = |n: u16, erase| MaskStroke {
            r: 0.04 + f64::from(n % 3) * 0.02,
            soft: 0.6,
            erase,
            pts: vec![n * 300, 300, 4000 - n * 200, 3000, n * 100, 2000],
        };
        let all: Vec<MaskStroke> = (0..8).map(|n| stroke(n, n % 3 == 2)).collect();
        let brushed = |s: &[MaskStroke]| {
            add(MaskShape::Brush {
                strokes: s.to_vec(),
            })
        };
        let mut grown = all[..5].to_vec();
        grown[4].pts.extend([10, 10]);
        let mut other = all[..5].to_vec();
        other[1].r = 0.2;
        let mut kept = Kept::default();
        let mut run = |masks: &[LocalMask]| {
            let got = kept.layers(masks, None, (&px, w, h), 0.0, None);
            let want = layers(masks, &px, w, h, 0.0, None);
            assert_eq!(got.on.len(), want.on.len());
            for (a, b) in got.on.iter().zip(&want.on) {
                assert!(a.grid == b.grid && a.add == b.add);
            }
            (got.on, kept.bytes())
        };
        for s in [
            &all[..1],
            &all[..4],
            &all[..5],
            &grown,
            &all[..5],
            &all[..4],
            &all[..2],
            &other,
            &all,
        ] {
            run(&[brushed(s)]);
        }
        let mut two = brushed(&all);
        two.parts.push(MaskPart {
            op: PartOp::Subtract,
            invert: false,
            shape: MaskShape::Brush { strokes: other },
        });
        run(&[two.clone()]);

        // A slider keeps the grid, a range replaces it, and what no mask uses goes.
        let cells = (w * h * 4) as u64;
        let (a, before) = run(&[two.clone()]);
        assert_eq!(before, 3 * cells);
        two.adjust.exposure_ev = -1.0;
        two.amount = 0.5;
        assert!(Arc::ptr_eq(&a[0].grid, &run(&[two.clone()]).0[0].grid));
        two.range.luma = Some([0.1, 0.2, 0.6, 0.8]);
        let (b, more) = run(&[two]);
        assert!(!Arc::ptr_eq(&a[0].grid, &b[0].grid));
        assert_eq!(more, 6 * cells);
        assert_eq!(run(&[]).1, 0);
    }
}
