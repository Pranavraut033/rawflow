// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 5 on the float frame (S02 §3.9, §3.13): one bilinear resample through `output_to_source`
//! (lens distortion → EXIF orientation → rotate → flip_h, flip_v → straighten → crop), then resize.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::lens::Undistort;
use crate::render::Frame32;
use rayon::prelude::*;

/// Resolved geometry of one photo (S01 §3.2 `geometry` op, after `resolve`). Plain values, defaults = identity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// 0, 90, 180 or 270 (clockwise).
    pub rotate: u32,
    /// Degrees; applied only when `|straighten| > 0.01` (v1 rule).
    pub straighten: f64,
    /// `[x, y, w, h]` as fractions of the straightened image.
    pub crop: [f64; 4],
    pub flip_h: bool,
    pub flip_v: bool,
    /// Preview only: the whole turned picture on its bounding canvas, crop ignored.
    pub uncropped: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            rotate: 0,
            straighten: 0.0,
            crop: [0.0, 0.0, 1.0, 1.0],
            flip_h: false,
            flip_v: false,
            uncropped: false,
        }
    }
}

/// Clockwise turn in degrees that EXIF `orientation` asks for (3, 6, 8; anything else: none).
fn orientation_turn(orientation: u16) -> u32 {
    match orientation {
        3 => 180,
        6 => 90,
        8 => 270,
        _ => 0,
    }
}

/// Clockwise turn in degrees of `Geometry::rotate` (90, 180, 270; anything else: none, as v1).
fn rotate_turn(rotate: u32) -> u32 {
    match rotate {
        90 | 180 | 270 => rotate,
        _ => 0,
    }
}

/// Size after a clockwise turn of `turn` degrees.
fn turned((w, h): (usize, usize), turn: u32) -> (usize, usize) {
    if turn == 90 || turn == 270 {
        (h, w)
    } else {
        (w, h)
    }
}

/// Position before a turn of `turn` degrees, for the position `(x, y)` after it (the index maps of
/// `image::imageops::rotate90/180/270`); `(pw, ph)` is the size after the turn.
fn unturn(turn: u32, x: f32, y: f32, (pw, ph): (f32, f32)) -> (f32, f32) {
    match turn {
        90 => (y, pw - 1.0 - x),
        180 => (pw - 1.0 - x, ph - 1.0 - y),
        270 => (ph - 1.0 - y, x),
        _ => (x, y),
    }
}

/// `unturn` on fractions of the image (S02 §3.5).
fn unturn_fraction(turn: u32, u: f32, v: f32) -> (f32, f32) {
    match turn {
        90 => (v, 1.0 - u),
        180 => (1.0 - u, 1.0 - v),
        270 => (1.0 - v, u),
        _ => (u, v),
    }
}

/// v1 `straighten` (render.rs 885–904): angle, source size and the rounded output size.
struct Straighten {
    c: f32,
    s: f32,
    w: f32,
    h: f32,
    ow: usize,
    oh: usize,
}

impl Straighten {
    fn new(deg: f64, w: usize, h: usize) -> Self {
        let (w, h) = (w as f32, h as f32);
        let (s, c) = (deg as f32).to_radians().sin_cos();
        let k = 1.0 / (c.abs() + s.abs() * w.max(h) / w.min(h));
        // At least 1×1, as v1.
        let (ow, oh) = (((w * k) as usize).max(1), ((h * k) as usize).max(1));
        Self { c, s, w, h, ow, oh }
    }

    /// Size of the canvas that holds the whole turned picture (round up).
    fn bounds(&self) -> (usize, usize) {
        let (c, s) = (self.c.abs(), self.s.abs());
        (
            (self.w * c + self.h * s).ceil() as usize,
            (self.w * s + self.h * c).ceil() as usize,
        )
    }
}

/// Everything about the chain that depends only on the geometry, the orientation and the buffer size.
struct Plan {
    turn_o: u32,
    turn_r: u32,
    flip_h: bool,
    flip_v: bool,
    /// Size after orientation, after rotate.
    after_o: (usize, usize),
    after_r: (usize, usize),
    straighten: Option<Straighten>,
    /// Crop origin and the output size.
    origin: (usize, usize),
    out: (usize, usize),
}

impl Plan {
    fn new(g: &Geometry, orientation: u16, full: (usize, usize)) -> Self {
        let turn_o = orientation_turn(orientation);
        let turn_r = rotate_turn(g.rotate);
        let after_o = turned(full, turn_o);
        let after_r = turned(after_o, turn_r);
        let mut straighten = (g.straighten.abs() > 0.01)
            .then(|| Straighten::new(g.straighten, after_r.0, after_r.1));
        let (iw, ih) = straighten.as_ref().map_or(after_r, |s| (s.ow, s.oh));
        if g.uncropped {
            // The bounding canvas, grown so that its offset to the kept picture is whole pixels.
            let out = straighten.as_mut().map_or(after_r, |s| {
                let (bw, bh) = s.bounds();
                let even = |b: usize, i: usize| i + 2 * b.saturating_sub(i).div_ceil(2);
                (s.ow, s.oh) = (even(bw, iw), even(bh, ih));
                (s.ow, s.oh)
            });
            return Self {
                turn_o,
                turn_r,
                flip_h: g.flip_h,
                flip_v: g.flip_v,
                after_o,
                after_r,
                straighten,
                origin: (0, 0),
                out,
            };
        }
        // v1 crop rounding (render.rs 873–880), in f64 on the straightened size.
        let [x, y, w, h] = g.crop;
        let cx = ((x * iw as f64) as usize).min(iw.saturating_sub(1));
        let cy = ((y * ih as f64) as usize).min(ih.saturating_sub(1));
        let cw = ((w * iw as f64) as usize).max(1).min(iw - cx);
        let ch = ((h * ih as f64) as usize).max(1).min(ih - cy);
        Self {
            turn_o,
            turn_r,
            flip_h: g.flip_h,
            flip_v: g.flip_v,
            after_o,
            after_r,
            straighten,
            origin: (cx, cy),
            out: (cw, ch),
        }
    }

    /// No pixel moves: no turn, no flip, no straighten, full crop.
    fn is_identity(&self) -> bool {
        self.turn_o == 0
            && self.turn_r == 0
            && !self.flip_h
            && !self.flip_v
            && self.straighten.is_none()
            && self.origin == (0, 0)
            && self.out == self.after_r
    }

    /// Output pixel `(x, y)` → position in the decoded buffer, before the lens.
    fn unlensed(&self, x: f32, y: f32) -> (f32, f32) {
        let (mut x, mut y) = (x + self.origin.0 as f32, y + self.origin.1 as f32);
        if let Some(s) = &self.straighten {
            let (dx, dy) = (x - s.ow as f32 / 2.0, y - s.oh as f32 / 2.0);
            (x, y) = (
                s.c * dx - s.s * dy + s.w / 2.0,
                s.s * dx + s.c * dy + s.h / 2.0,
            );
        }
        let size_r = (self.after_r.0 as f32, self.after_r.1 as f32);
        if self.flip_v {
            y = size_r.1 - 1.0 - y;
        }
        if self.flip_h {
            x = size_r.0 - 1.0 - x;
        }
        (x, y) = unturn(self.turn_r, x, y, size_r);
        (x, y) = unturn(
            self.turn_o,
            x,
            y,
            (self.after_o.0 as f32, self.after_o.1 as f32),
        );
        (x, y)
    }

    /// Output pixel `(x, y)` → position in the decoded buffer.
    fn source(&self, x: f32, y: f32, lens: Option<&Undistort>) -> (f32, f32) {
        let (x, y) = self.unlensed(x, y);
        match lens {
            Some(l) => l.map(x, y),
            None => (x, y),
        }
    }
}

/// Size of the stage-5 output for a decoded buffer of `full` = `(w, h)` (S02 §3.9 rounding rules).
pub fn output_size(g: &Geometry, orientation: u16, full: (usize, usize)) -> (usize, usize) {
    Plan::new(g, orientation, full).out
}

/// Pixel `(x, y)` of the stage-5 output → position in the decoded buffer of size `full` (S02 §3.13),
/// lens distortion included when `knots` is `Some`.
///
/// Cost: every call rebuilds the plan and, with knots, scans the frame edge for the lens zoom
/// (about 260 knot lookups). Callers mapping many pixels build a [`Mapper`] once instead.
pub fn output_to_source(
    x: f32,
    y: f32,
    g: &Geometry,
    orientation: u16,
    knots: Option<&[f32]>,
    full: (usize, usize),
) -> (f32, f32) {
    Mapper::new(g, orientation, knots, full).map(x, y)
}

/// `output_to_source` with the per-image work done once: build it from the same arguments, then
/// call `map` for each pixel.
pub struct Mapper<'a> {
    plan: Plan,
    lens: Option<Undistort<'a>>,
    full: (usize, usize),
}

impl<'a> Mapper<'a> {
    pub fn new(
        g: &Geometry,
        orientation: u16,
        knots: Option<&'a [f32]>,
        full: (usize, usize),
    ) -> Self {
        Self {
            plan: Plan::new(g, orientation, full),
            lens: knots.and_then(|k| Undistort::new(k, full.0 as f32, full.1 as f32)),
            full,
        }
    }

    /// Pixel `(x, y)` of the stage-5 output → position in the decoded buffer.
    pub fn map(&self, x: f32, y: f32) -> (f32, f32) {
        self.plan.source(x, y, self.lens.as_ref())
    }

    /// As `map`, plus whether the unlensed position lies on the turned picture: −0.5 ≤ ux ≤ W−0.5, same for y
    /// (W, H = `full`); NaN counts as outside.
    pub fn map_inside(&self, x: f32, y: f32) -> ((f32, f32), bool) {
        let (ux, uy) = self.plan.unlensed(x, y);
        let (w, h) = (self.full.0 as f32, self.full.1 as f32);
        let inside = (-0.5..=w - 0.5).contains(&ux) && (-0.5..=h - 0.5).contains(&uy);
        let pos = match self.lens.as_ref() {
            Some(l) => l.map(ux, uy),
            None => (ux, uy),
        };
        (pos, inside)
    }
}

/// g.crop and g.uncropped ignored. (iw, ih) = kept output with crop [0,0,1,1]; (BW, BH) = uncropped output.
/// inscribed = [(BW−iw)/2/BW, (BH−ih)/2/BH, iw/BW, ih/BH] (the offsets are whole pixels); aspect = iw/ih.
pub fn crop_space(g: &Geometry, orientation: u16, full: (usize, usize)) -> ([f64; 4], f64) {
    let kept = Geometry {
        crop: [0.0, 0.0, 1.0, 1.0],
        uncropped: false,
        ..*g
    };
    let (iw, ih) = Plan::new(&kept, orientation, full).out;
    let (bw, bh) = Plan::new(
        &Geometry {
            uncropped: true,
            ..kept
        },
        orientation,
        full,
    )
    .out;
    let (iw, ih, bw, bh) = (
        iw as f64,
        ih as f64,
        (bw as f64).max(1.0),
        (bh as f64).max(1.0),
    );
    (
        [(bw - iw) / 2.0 / bw, (bh - ih) / 2.0 / bh, iw / bw, ih / bh],
        iw / ih,
    )
}

/// A click `(u, v)` in 0..1 on the displayed image → 0..1 of the decoded buffer `w × h` (S02 §3.5).
pub fn view_to_source(
    u: f32,
    v: f32,
    g: &Geometry,
    orientation: u16,
    w: usize,
    h: usize,
) -> (f32, f32) {
    let [cx, cy, cw, ch] = g.crop.map(|c| c as f32);
    let (mut u, mut v) = (cx + u * cw, cy + v * ch);
    let turn_o = orientation_turn(orientation);
    let turn_r = rotate_turn(g.rotate);
    if g.straighten.abs() > 0.01 {
        let (rw, rh) = turned(turned((w, h), turn_o), turn_r);
        let s = Straighten::new(g.straighten, rw, rh);
        let (dx, dy) = ((u - 0.5) * s.ow as f32, (v - 0.5) * s.oh as f32);
        (u, v) = (
            (s.c * dx - s.s * dy) / s.w + 0.5,
            (s.s * dx + s.c * dy) / s.h + 0.5,
        );
    }
    if g.flip_v {
        v = 1.0 - v;
    }
    if g.flip_h {
        u = 1.0 - u;
    }
    (u, v) = unturn_fraction(turn_r, u, v);
    unturn_fraction(turn_o, u, v)
}

/// v1 `bilinear` on floats: neighbour indices clamped to the frame, no rounding.
/// Stage 5 assumes finite input: at a whole-pixel position an inf/NaN neighbour (weight 0) still gives NaN.
pub(crate) fn bilinear(f: &Frame32, x: f32, y: f32) -> [f32; 3] {
    let (wm, hm) = (f.w as i64 - 1, f.h as i64 - 1);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |xx: i64, yy: i64| {
        let i = yy.clamp(0, hm) as usize * f.w + xx.clamp(0, wm) as usize;
        f.px.get(i).copied().unwrap_or([0.0; 3])
    };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        let mut out = [0.0f32; 3];
        for ((o, a), b) in out.iter_mut().zip(a).zip(b) {
            *o = a * (1.0 - t) + b * t;
        }
        out
    };
    let (x1, y1) = (x0.saturating_add(1), y0.saturating_add(1));
    let top = mix(get(x0, y0), get(x1, y0), fx);
    let bot = mix(get(x0, y1), get(x1, y1), fx);
    mix(top, bot, fy)
}

/// Stage 5 resample (S02 §3.9): identity returns `f` unchanged (no copy); whole-pixel moves equal
/// v1's bytes after `quantize8`; rows are computed in parallel, each pixel by one thread.
pub fn apply(f: Frame32, g: &Geometry, orientation: u16, knots: Option<&[f32]>) -> Frame32 {
    let mapper = Mapper::new(g, orientation, knots, (f.w, f.h));
    if (mapper.plan.is_identity() && mapper.lens.is_none()) || f.w == 0 || f.h == 0 {
        return f;
    }
    let (ow, oh) = mapper.plan.out;
    let mut px = vec![[0.0f32; 3]; ow * oh];
    px.par_chunks_mut(ow).enumerate().for_each(|(j, row)| {
        for (i, out) in row.iter_mut().enumerate() {
            let (sx, sy) = mapper.map(i as f32, j as f32);
            *out = bilinear(&f, sx, sy);
        }
    });
    Frame32 { px, w: ow, h: oh }
}

/// Size `image::DynamicImage::resize(max, max, _)` gives (aspect kept, rounded, at least 1).
fn fit(w: usize, h: usize, max: u32) -> (usize, usize) {
    let ratio = (max as f64 / w as f64).min(max as f64 / h as f64);
    (
        ((w as f64 * ratio).round() as usize).max(1),
        ((h as f64 * ratio).round() as usize).max(1),
    )
}

/// Triangle-filter taps for each of `dst` outputs over `src` inputs: first input index and
/// weights summing to 1 (image's `resize` arithmetic).
fn triangle_taps(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = src as f32 / dst as f32;
    let scale = ratio.max(1.0);
    (0..dst)
        .map(|i| {
            let center = (i as f32 + 0.5) * ratio;
            let left = ((center - scale).floor() as i64).clamp(0, src as i64 - 1);
            let right = ((center + scale).ceil() as i64).clamp(left + 1, src as i64);
            let mut weights: Vec<f32> = (left..right)
                .map(|j| (1.0 - ((j as f32 - (center - 0.5)) / scale).abs()).max(0.0))
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                weights.iter_mut().for_each(|w| *w /= sum);
            }
            (left as usize, weights)
        })
        .collect()
}

/// Longest side > `max` → `Triangle` filter to fit, on the float frame (S02 §3.9); else unchanged.
pub fn resize(f: Frame32, max: u32) -> Frame32 {
    if f.w == 0 || f.h == 0 || f.w.max(f.h) as u64 <= max as u64 {
        return f;
    }
    let (nw, nh) = fit(f.w, f.h, max);
    let (taps_x, taps_y) = (triangle_taps(f.w, nw), triangle_taps(f.h, nh));
    // Vertical pass first (as image's `resize`), then horizontal; taps summed in a fixed order.
    let mut tmp = vec![[0.0f32; 3]; f.w * nh];
    tmp.par_chunks_mut(f.w)
        .zip(taps_y.par_iter())
        .for_each(|(row, (start, weights))| {
            for (k, wt) in weights.iter().enumerate() {
                let from = (start + k) * f.w;
                let src = f.px.get(from..from + f.w).unwrap_or(&[]);
                for (o, s) in row.iter_mut().zip(src) {
                    for (oc, sc) in o.iter_mut().zip(s) {
                        *oc += wt * sc;
                    }
                }
            }
        });
    let mut px = vec![[0.0f32; 3]; nw * nh];
    px.par_chunks_mut(nw)
        .zip(tmp.par_chunks(f.w))
        .for_each(|(row, src_row)| {
            for (o, (start, weights)) in row.iter_mut().zip(&taps_x) {
                let src = src_row.get(*start..start + weights.len()).unwrap_or(&[]);
                for (wt, s) in weights.iter().zip(src) {
                    for (oc, sc) in o.iter_mut().zip(s) {
                        *oc += wt * sc;
                    }
                }
            }
        });
    Frame32 { px, w: nw, h: nh }
}
