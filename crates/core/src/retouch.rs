// SPDX-License-Identifier: GPL-3.0-or-later
//! Retouch spots (S01 `retouch`) on the scene-linear decode, before every other stage. `heal` copies a source circle
//! and adds a smooth correction: the difference (target − source) on the circle's edge, carried inward by Laplace's
//! equation, so the copy meets its surroundings without a seam. `clone` copies the circle as it is. `red_eye` takes the red out where it dominates.
//! rawflow's own formulas (not ported from darktable or RapidRAW).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::{Spot, SpotKind};
use rayon::prelude::*;

/// Nodes per side of the grid the correction is solved on (48 cells), so a large spot costs no more than a small one.
const GRID: usize = 49;
/// How much `red_eye` darkens what it corrects.
const PUPIL: f32 = 0.8;

type Px = [f32; 3];

/// A fraction 0..1 of `n` pixels → pixel index space, where pixel `i` has its centre at `i` (as `geometry::Mapper`).
pub(crate) fn to_px(f: f64, n: usize) -> f32 {
    (f * n as f64 - 0.5) as f32
}

/// The inverse of `to_px`, on a 1e-6 grid (under 0.01 px) so stored documents stay short.
pub(crate) fn to_frac(p: f32, n: usize) -> f64 {
    let f = (f64::from(p) + 0.5) / n.max(1) as f64;
    (f * 1e6).round() / 1e6
}

/// `px` (`w × h`) read with the indices clamped to the frame.
fn at(px: &[Px], w: usize, h: usize, x: i64, y: i64) -> Px {
    let x = x.clamp(0, w as i64 - 1) as usize;
    let y = y.clamp(0, h as i64 - 1) as usize;
    px.get(y * w + x).copied().unwrap_or_default()
}

fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A spot in pixels.
struct Circle {
    cx: f32,
    cy: f32,
    r: f32,
    feather: f32,
}

impl Circle {
    /// 1 in the core, falling to 0 at the radius; 0 outside.
    fn weight(&self, x: usize, y: usize) -> f32 {
        let d = (x as f32 - self.cx).hypot(y as f32 - self.cy);
        if d >= self.r {
            return 0.0;
        }
        let soft = self.r * self.feather;
        if soft <= 0.0 {
            1.0
        } else {
            1.0 - smoothstep(self.r - soft, self.r, d)
        }
    }

    /// Runs `f(x, y, weight, pixel)` on every pixel of the circle, rows in parallel.
    fn each(
        &self,
        px: &mut [Px],
        w: usize,
        h: usize,
        f: impl Fn(usize, usize, f32, &mut Px) + Sync,
    ) {
        let lo = |c: f32| (c - self.r).ceil().max(0.0) as usize;
        let hi = |c: f32, n: usize| (((c + self.r).floor() + 1.0).max(0.0) as usize).min(n);
        let (x0, x1, y0, y1) = (lo(self.cx), hi(self.cx, w), lo(self.cy), hi(self.cy, h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        px.par_chunks_mut(w)
            .enumerate()
            .skip(y0)
            .take(y1 - y0)
            .for_each(|(y, row)| {
                for (x, p) in row.iter_mut().enumerate().take(x1).skip(x0) {
                    let k = self.weight(x, y);
                    if k > 0.0 {
                        f(x, y, k, p);
                    }
                }
            });
    }
}

/// Applies `spots` in list order to the `w × h` scene-linear image. No spots: `px` is not touched.
pub fn apply(px: &mut [Px], w: usize, h: usize, spots: &[Spot]) {
    if w == 0 || h == 0 || px.len() != w * h {
        return;
    }
    for s in spots {
        let c = Circle {
            cx: to_px(s.x, w),
            cy: to_px(s.y, h),
            r: (s.r * w as f64) as f32,
            feather: s.feather as f32,
        };
        // Validated documents hold neither; a NaN fails the comparison too.
        if !(c.r > 0.0 && c.cx.is_finite() && c.cy.is_finite()) {
            continue;
        }
        match (s.kind, s.sx, s.sy) {
            (kind @ (SpotKind::Heal | SpotKind::Clone), Some(sx), Some(sy)) => {
                // Whole pixels, so the copied grain is not blurred.
                let off = (
                    ((sx - s.x) * w as f64).round() as i64,
                    ((sy - s.y) * h as f64).round() as i64,
                );
                let fit = (kind == SpotKind::Heal).then(|| Correction::solve(px, w, h, &c, off));
                copy(px, w, h, &c, off, fit.as_ref());
            }
            (SpotKind::Heal | SpotKind::Clone, ..) => {}
            (SpotKind::RedEye, ..) => red_eye(px, w, h, &c),
        }
    }
}

/// The circle `(dx, dy)` away over `c`, with `fit` added when there is one (`heal`).
fn copy(
    px: &mut [Px],
    w: usize,
    h: usize,
    c: &Circle,
    (dx, dy): (i64, i64),
    fit: Option<&Correction>,
) {
    // The source is copied first: it may overlap the circle being written.
    let (x0, y0) = ((c.cx - c.r).floor() as i64, (c.cy - c.r).floor() as i64);
    let side = (2.0 * c.r).ceil() as usize + 2;
    let mut src = vec![[0.0f32; 3]; side * side];
    src.par_chunks_mut(side).enumerate().for_each(|(j, row)| {
        for (i, p) in row.iter_mut().enumerate() {
            *p = at(px, w, h, x0 + i as i64 + dx, y0 + j as i64 + dy);
        }
    });
    c.each(px, w, h, |x, y, k, p| {
        let i = (y as i64 - y0) as usize * side + (x as i64 - x0) as usize;
        let s = src.get(i).copied().unwrap_or(*p);
        let add = fit.map_or([0.0; 3], |f| f.sample(x as f32, y as f32));
        for ((o, s), a) in p.iter_mut().zip(s).zip(add) {
            // Never below 0, except where the pixels are (a decode whose `wb_preset` is still to come).
            let floor = s.min(*o).min(0.0);
            *o += ((s + a).max(floor) - *o) * k;
        }
    });
}

/// The smooth difference (target − source) over a spot's bounding square.
struct Correction {
    n: usize,
    /// Position of node (0, 0) and the node spacing, in pixels.
    x0: f32,
    y0: f32,
    step: f32,
    v: Vec<Px>,
}

impl Correction {
    fn solve(px: &[Px], w: usize, h: usize, c: &Circle, (dx, dy): (i64, i64)) -> Self {
        let n = ((2.0 * c.r).ceil() as usize + 1).clamp(5, GRID);
        let step = 2.0 * c.r / (n - 1) as f32;
        let mid = (n - 1) as f32 / 2.0;
        // The mean difference around a point of the ring: a box as wide as a cell, at least 3 × 3, so the grain of
        // single pixels does not spread inward.
        let k = ((step / 2.0) as i64).max(1);
        let diff = |x: f32, y: f32| {
            let (x, y) = (x.round() as i64, y.round() as i64);
            let mut sum = [0.0f32; 3];
            for yy in y - k..=y + k {
                for xx in x - k..=x + k {
                    let (t, s) = (at(px, w, h, xx, yy), at(px, w, h, xx + dx, yy + dy));
                    for ((o, t), s) in sum.iter_mut().zip(t).zip(s) {
                        *o += t - s;
                    }
                }
            }
            let count = ((2 * k + 1) * (2 * k + 1)) as f32;
            sum.map(|v| v / count)
        };
        // Nodes on or outside the circle hold the value of the ring point in their direction; the others are solved.
        let mut v = vec![[0.0f32; 3]; n * n];
        let mut inside = Vec::new();
        let (mut mean, mut edge) = ([0.0f32; 3], 0.0f32);
        for (i, o) in v.iter_mut().enumerate() {
            let (gx, gy) = ((i % n) as f32 - mid, (i / n) as f32 - mid);
            let d = gx.hypot(gy);
            if d < mid - 1e-3 {
                inside.push(i);
                continue;
            }
            *o = diff(c.cx + gx / d * c.r, c.cy + gy / d * c.r);
            for (m, x) in mean.iter_mut().zip(*o) {
                *m += x;
            }
            edge += 1.0;
        }
        for &i in &inside {
            if let Some(o) = v.get_mut(i) {
                *o = mean.map(|m| m / edge.max(1.0));
            }
        }
        // Gauss-Seidel with over-relaxation; 2n sweeps bring the error under 1e-5 of the start's.
        let omega = 2.0 / (1.0 + (std::f32::consts::PI / (n - 1) as f32).sin());
        for _ in 0..2 * n {
            for &i in &inside {
                let near =
                    [i - 1, i + 1, i - n, i + n].map(|j| v.get(j).copied().unwrap_or_default());
                let mut sum = [0.0f32; 3];
                for p in near {
                    for (s, x) in sum.iter_mut().zip(p) {
                        *s += x;
                    }
                }
                if let Some(o) = v.get_mut(i) {
                    for (o, s) in o.iter_mut().zip(sum) {
                        *o += omega * (s / 4.0 - *o);
                    }
                }
            }
        }
        Self {
            n,
            x0: c.cx - c.r,
            y0: c.cy - c.r,
            step,
            v,
        }
    }

    /// Bilinear between the nodes.
    fn sample(&self, x: f32, y: f32) -> Px {
        let last = (self.n - 1) as f32;
        let gx = ((x - self.x0) / self.step).clamp(0.0, last);
        let gy = ((y - self.y0) / self.step).clamp(0.0, last);
        let (i, j) = ((gx as usize).min(self.n - 2), (gy as usize).min(self.n - 2));
        let (fx, fy) = (gx - i as f32, gy - j as f32);
        let node = |i: usize, j: usize| self.v.get(j * self.n + i).copied().unwrap_or_default();
        let mut out = [0.0f32; 3];
        for (p, k) in [
            (node(i, j), (1.0 - fx) * (1.0 - fy)),
            (node(i + 1, j), fx * (1.0 - fy)),
            (node(i, j + 1), (1.0 - fx) * fy),
            (node(i + 1, j + 1), fx * fy),
        ] {
            for (o, v) in out.iter_mut().zip(p) {
                *o += v * k;
            }
        }
        out
    }
}

/// Red that dominates (from 1.5 × the mean of green and blue, in full from 2 ×) becomes that mean, a little darker.
/// The ratio is taken gamma-encoded: in linear light ordinary skin is already past 2 ×.
fn red_eye(px: &mut [Px], w: usize, h: usize, c: &Circle) {
    c.each(px, w, h, |_, _, k, p| {
        let [r, g, b] = *p;
        let m = ((g + b) / 2.0).max(0.0);
        let k = k * smoothstep(1.5, 2.0, (r.max(0.0) / m.max(1e-6)).powf(1.0 / 2.2));
        if k > 0.0 {
            for (o, t) in p.iter_mut().zip([m, g, b]) {
                *o += (t * PUPIL - *o) * k;
            }
        }
    });
}

/// Where a heal or clone of the circle at (`x`, `y`) with radius `r` (fractions as in `Spot`) should copy from: of 12 directions
/// at 2.5 and 4 radii, the circle inside the frame that is smoothest and closest in colour to the target's surroundings.
pub fn suggest_source(px: &[Px], w: usize, h: usize, x: f64, y: f64, r: f64) -> (f64, f64) {
    if w == 0 || h == 0 {
        return (x, y);
    }
    let (cx, cy, r) = (to_px(x, w), to_px(y, h), (r * w as f64) as f32);
    let around = |cx: f32, cy: f32, d: f32| {
        (0..12).map(move |i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            (cx + c * d, cy + s * d)
        })
    };
    let read =
        |(x, y): (f32, f32)| at(px, w, h, x.round() as i64, y.round() as i64).map(|c| c.max(0.0));
    // Mean and variance per channel of the pixels at `pts`.
    let stats = |pts: &mut dyn Iterator<Item = (f32, f32)>| {
        let (mut n, mut sum, mut sq) = (0.0f32, [0.0f32; 3], [0.0f32; 3]);
        for p in pts {
            n += 1.0;
            for ((s, q), v) in sum.iter_mut().zip(&mut sq).zip(read(p)) {
                *s += v;
                *q += v * v;
            }
        }
        let mean = sum.map(|s| s / n.max(1.0));
        let mut var = sq.map(|q| q / n.max(1.0));
        for (v, m) in var.iter_mut().zip(mean) {
            *v = (*v - m * m).max(0.0);
        }
        (mean, var)
    };
    // Just outside the circle, clear of the blemish itself.
    let (want, _) = stats(&mut around(cx, cy, r * 1.15).chain(around(cx, cy, r * 1.3)));
    let score = |(sx, sy): (f32, f32)| {
        const STEPS: i32 = 12;
        let mut disc = (-STEPS..=STEPS)
            .flat_map(|j| (-STEPS..=STEPS).map(move |i| (i, j)))
            .filter(|(i, j)| i * i + j * j <= STEPS * STEPS)
            .map(|(i, j)| {
                let k = r / STEPS as f32;
                (sx + i as f32 * k, sy + j as f32 * k)
            });
        let (mean, var) = stats(&mut disc);
        let off: f32 = mean.iter().zip(want).map(|(a, b)| (a - b).powi(2)).sum();
        off + var.iter().sum::<f32>()
    };
    let (xm, ym) = ((w - 1) as f32, (h - 1) as f32);
    let fits = |&(x, y): &(f32, f32)| x >= r && y >= r && x + r <= xm && y + r <= ym;
    let best = around(cx, cy, 2.5 * r)
        .chain(around(cx, cy, 4.0 * r))
        .filter(fits)
        .min_by(|a, b| score(*a).total_cmp(&score(*b)));
    let (sx, sy) = best.unwrap_or_else(|| {
        // A circle too large for any of them: the candidate pushed into the frame that stays farthest away.
        let push = |v: f32, max: f32| {
            if 2.0 * r <= max {
                v.max(r).min(max - r)
            } else {
                max / 2.0
            }
        };
        let far = |p: &(f32, f32)| (p.0 - cx).hypot(p.1 - cy);
        around(cx, cy, 2.5 * r)
            .map(|(x, y)| (push(x, xm), push(y, ym)))
            .max_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap_or((cx, cy))
    });
    (
        to_frac(sx, w).clamp(0.0, 1.0),
        to_frac(sy, h).clamp(0.0, 1.0),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const W: usize = 200;
    const H: usize = 120;

    fn heal_spot(x: f64, y: f64, r: f64, sx: f64, sy: f64) -> Spot {
        Spot {
            kind: SpotKind::Heal,
            x,
            y,
            r,
            feather: 0.5,
            sx: Some(sx),
            sy: Some(sy),
        }
    }

    fn eye(feather: f64) -> Spot {
        Spot {
            kind: SpotKind::RedEye,
            x: 0.5,
            y: 0.5,
            r: 0.1,
            feather,
            sx: None,
            sy: None,
        }
    }

    /// A curved gradient: the difference between two places of it is not constant, so the copy needs the solve.
    fn sky(x: usize, y: usize) -> Px {
        let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
        [
            0.2 + 0.5 * u * u,
            0.3 + 0.4 * u * v,
            0.6 - 0.3 * v * v + 0.1 * u,
        ]
    }

    fn image(f: impl Fn(usize, usize) -> Px) -> Vec<Px> {
        (0..W * H).map(|i| f(i % W, i / W)).collect()
    }

    fn dist(i: usize, x: f64, y: f64) -> f32 {
        ((i % W) as f32 - to_px(x, W)).hypot((i / W) as f32 - to_px(y, H))
    }

    #[test]
    fn retouch_no_spots_leaves_the_buffer() {
        let before = image(sky);
        let mut px = before.clone();
        apply(&mut px, W, H, &[]);
        assert_eq!(px, before);
    }

    #[test]
    fn retouch_heal_stays_inside_its_circle() {
        let before = image(|x, y| {
            let n = ((x * 7919 + y * 104_729) % 97) as f32 / 97.0;
            [n, 1.0 - n, 0.5 * n]
        });
        for spot in [
            heal_spot(0.5, 0.5, 0.08, 0.7, 0.5),
            // The source overlaps the target, and both hang over the frame's edge.
            heal_spot(0.01, 0.02, 0.1, 0.05, 0.01),
            // Coarser than one pixel per cell.
            heal_spot(0.5, 0.5, 0.24, 0.4, 0.5),
        ] {
            let mut px = before.clone();
            apply(&mut px, W, H, std::slice::from_ref(&spot));
            let r = (spot.r * W as f64) as f32;
            let mut changed = 0;
            for (i, (a, b)) in px.iter().zip(&before).enumerate() {
                assert!(a.iter().all(|v| v.is_finite()));
                if dist(i, spot.x, spot.y) >= r {
                    assert_eq!(a, b, "pixel {i} outside the circle");
                } else if a != b {
                    changed += 1;
                }
            }
            assert!(changed > 100, "{changed}");
        }
    }

    #[test]
    fn retouch_heal_takes_a_dot_out_of_a_gradient() {
        for r in [0.05, 0.2] {
            let spot = heal_spot(0.4, 0.5, r, 0.7, 0.55);
            let dot = (r * W as f64 * 0.4) as f32;
            let mut px = image(sky);
            for (i, p) in px.iter_mut().enumerate() {
                if dist(i, spot.x, spot.y) < dot {
                    *p = [0.01; 3];
                }
            }
            apply(&mut px, W, H, std::slice::from_ref(&spot));
            for (i, p) in px.iter().enumerate() {
                if dist(i, spot.x, spot.y) < dot {
                    let want = sky(i % W, i / W);
                    for (a, b) in p.iter().zip(want) {
                        assert!((a - b).abs() < 0.02, "r {r}, pixel {i}: {a} for {b}");
                    }
                }
            }
        }
    }

    /// S02-A73: a clone is its source, pixel for pixel, where a heal takes on the light around the spot; the soft edge
    /// mixes the two, and nothing outside the circle moves.
    #[test]
    fn s02_a73_clone_copies_without_correction() {
        let before = image(|x, y| {
            let light = if x < 100 { 0.1 } else { 0.6 };
            [light + ((x * 7 + y * 13) % 10) as f32 / 100.0, light, -0.01]
        });
        let spot = |kind, feather| Spot {
            kind,
            feather,
            ..heal_spot(0.25, 0.5, 0.05, 0.75, 0.5)
        };
        let run = |s: Spot| {
            let mut px = before.clone();
            apply(&mut px, W, H, &[s]);
            px
        };
        let (hard, soft) = (
            run(spot(SpotKind::Clone, 0.0)),
            run(spot(SpotKind::Clone, 0.5)),
        );
        let healed = run(spot(SpotKind::Heal, 0.0));
        let r = (0.05 * W as f64) as f32;
        for i in 0..before.len() {
            let d = dist(i, 0.25, 0.5);
            if d >= r {
                assert_eq!((hard[i], soft[i]), (before[i], before[i]), "pixel {i}");
                continue;
            }
            // Half the frame to the right.
            let source = before[i + W / 2];
            for c in 0..3 {
                assert!((hard[i][c] - source[c]).abs() < 1e-6, "pixel {i}");
                let (lo, hi) = (before[i][c].min(source[c]), before[i][c].max(source[c]));
                assert!((lo - 1e-6..=hi + 1e-6).contains(&soft[i][c]), "pixel {i}");
            }
            assert!(hard[i][1] > 0.59 && healed[i][1] < 0.2, "pixel {i}");
        }
        // Without a source, which no valid document holds, nothing happens.
        let bare = Spot {
            sx: None,
            sy: None,
            ..spot(SpotKind::Clone, 0.0)
        };
        assert_eq!(run(bare), before);
    }

    #[test]
    fn retouch_keeps_colours_outside_srgb() {
        let c = [0.5, 0.3, -0.1];
        let mut px = image(|_, _| c);
        apply(&mut px, W, H, &[heal_spot(0.5, 0.5, 0.05, 0.3, 0.5)]);
        let off = px.iter().flatten().zip(c.iter().cycle());
        assert!(off.clone().all(|(a, b)| (a - b).abs() < 1e-5));
        let mut px = image(|_, _| [0.5, -0.02, 0.03]);
        apply(&mut px, W, H, &[eye(0.0)]);
        assert!(px.iter().flatten().all(|v| v.is_finite()));
        assert!(px.iter().any(|p| p[0] < 0.1), "the red goes");
    }

    #[test]
    fn retouch_red_eye_takes_red_only() {
        let mid = (H / 2) * W + W / 2;
        let mut red = image(|_, _| [0.6, 0.08, 0.1]);
        apply(&mut red, W, H, &[eye(0.5)]);
        let [r, g, b] = red[mid];
        assert!(r <= 0.09 + 1e-6 && g <= 0.08 && b <= 0.1, "{:?}", red[mid]);
        assert_eq!(red[0], [0.6, 0.08, 0.1]);
        let grey = image(|_, _| [0.3; 3]);
        let mut px = grey.clone();
        apply(&mut px, W, H, &[eye(0.0)]);
        assert_eq!(px, grey);
        // Skin, sRGB (200, 150, 130) in linear light: a circle wider than the pupil leaves the eyelid alone.
        let skin = image(|_, _| [0.578, 0.305, 0.223]);
        let mut px = skin.clone();
        apply(&mut px, W, H, &[eye(0.0)]);
        assert_eq!(px, skin);
    }

    #[test]
    fn retouch_suggested_source_is_in_the_frame_and_clean() {
        let px = image(sky);
        for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.5, 0.5), (0.02, 0.9)] {
            for r in [0.001, 0.02, 0.1, 0.25] {
                let (sx, sy) = suggest_source(&px, W, H, x, y, r);
                assert!((0.0..=1.0).contains(&sx) && (0.0..=1.0).contains(&sy));
                let mut doc = crate::edit::EditDoc::default();
                doc.add_spot(heal_spot(x, y, r, sx, sy)).unwrap();
            }
        }
        // Texture everywhere but to the right of the spot: the source is there.
        let px = image(|x, y| {
            if x > 100 || (x + y) % 2 == 0 {
                [0.5; 3]
            } else {
                [0.0; 3]
            }
        });
        let (sx, _) = suggest_source(&px, W, H, 0.48, 0.5, 0.05);
        assert!(sx > 0.55, "{sx}");
    }
}
