// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 5 on the float frame (S02 §3.9, §3.13): one Catmull-Rom resample through `output_to_source`
//! (lens distortion → EXIF orientation → rotate → flip_h, flip_v → straighten → perspective → crop), then resize.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::lens::Undistort;
use crate::render::{srgb_decode, srgb_encode, Frame32};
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
    /// Vertical keystone perspective correction in -100..100 (0 = none; positive widens top).
    pub vertical: f32,
    /// Horizontal keystone perspective correction in -100..100 (0 = none; positive widens left).
    pub horizontal: f32,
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
            vertical: 0.0,
            horizontal: 0.0,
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

/// Forward inverse of `unturn`: position after a clockwise turn of `turn` degrees, given `(x, y)`
/// before it in a buffer of size `(bw, bh)`.
fn turn_pos(turn: u32, x: f32, y: f32, (bw, bh): (f32, f32)) -> (f32, f32) {
    match turn {
        90 => (bh - 1.0 - y, x),
        180 => (bw - 1.0 - x, bh - 1.0 - y),
        270 => (y, bw - 1.0 - x),
        _ => (x, y),
    }
}

/// `unturn` on fractions of the image (S02 §3.5).
pub(crate) fn unturn_fraction(turn: u32, u: f32, v: f32) -> (f32, f32) {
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

/// Keystone homography strength at slider ±100 (`|kx| + |ky| ≤ 0.6 < 1`, so no singularity on the frame).
pub(crate) const PERSPECTIVE_MAX_K: f32 = 0.3;
/// Threshold below which vertical/horizontal perspective is treated as identity.
pub(crate) const PERSPECTIVE_EPS: f32 = 1e-4;

/// Keystone homography on a frame of size `(w, h)` (after orientation, rotate, flips and straighten).
///
/// In centred normalised coordinates `u = (x − w/2) / (w/2)`, `v = (y − h/2) / (h/2)`:
/// - Forward (source → rectified): `(u', v') = (u, v) / (1 + kx·u + ky·v)`.
///   Positive `vertical` (`ky > 0`) widens the top (`v = −1`) and narrows the bottom (`v = +1`).
///   Positive `horizontal` (`kx > 0`) widens the left height (`u = −1`) and narrows the right (`u = +1`).
/// - Inverse (rectified → source): `(u, v) = (u', v') / (1 − kx·u' − ky·v')`.
///
/// The kept output `(ow, oh)` is the largest centred inscribed rectangle of aspect `w:h` inside the
/// forward-warped quad (`scale = 1 / (1 + |kx| + |ky|)`), so every kept pixel maps inside `[0, w] × [0, h]`.
struct Perspective {
    kx: f32,
    ky: f32,
    w: f32,
    h: f32,
    ow: usize,
    oh: usize,
}

impl Perspective {
    fn new(vertical: f32, horizontal: f32, w: usize, h: usize) -> Self {
        let (w, h) = ((w as f32).max(1.0), (h as f32).max(1.0));
        let ky = (vertical.clamp(-100.0, 100.0) / 100.0) * PERSPECTIVE_MAX_K;
        let kx = (horizontal.clamp(-100.0, 100.0) / 100.0) * PERSPECTIVE_MAX_K;
        let s = 1.0 / (1.0 + kx.abs() + ky.abs());
        let ow = ((w * s) as usize).max(1);
        let oh = ((h * s) as usize).max(1);
        Self {
            kx,
            ky,
            w,
            h,
            ow,
            oh,
        }
    }

    /// Output `(x, y)` → source `(sx, sy)` before perspective. Returns `(NaN, NaN)` past the horizon.
    fn inverse(&self, x: f32, y: f32) -> (f32, f32) {
        let (hw, hh) = (self.w / 2.0, self.h / 2.0);
        let (u, v) = (
            (x - self.ow as f32 / 2.0) / hw,
            (y - self.oh as f32 / 2.0) / hh,
        );
        let d = 1.0 - self.kx * u - self.ky * v;
        if d <= 1e-6 {
            return (f32::NAN, f32::NAN);
        }
        ((u / d) * hw + hw, (v / d) * hh + hh)
    }

    /// Source `(x, y)` before perspective → output `(ox, oy)` after perspective.
    fn forward(&self, x: f32, y: f32) -> (f32, f32) {
        let (hw, hh) = (self.w / 2.0, self.h / 2.0);
        let (u, v) = ((x - hw) / hw, (y - hh) / hh);
        let d = 1.0 + self.kx * u + self.ky * v;
        if d <= 1e-6 {
            return (f32::NAN, f32::NAN);
        }
        (
            (u / d) * hw + self.ow as f32 / 2.0,
            (v / d) * hh + self.oh as f32 / 2.0,
        )
    }

    /// Symmetric bounding canvas centred on `(ow/2, oh/2)` enclosing all four warped corners of `[0, w] × [0, h]`.
    fn bounds(&self) -> (usize, usize) {
        let max_scale = 1.0 / (1.0 - self.kx.abs() - self.ky.abs());
        (
            (self.w * max_scale).ceil() as usize,
            (self.h * max_scale).ceil() as usize,
        )
    }
}

/// Everything about the chain that depends only on the geometry, the orientation and the buffer size.
struct Plan {
    turn_o: u32,
    turn_r: u32,
    flip_h: bool,
    flip_v: bool,
    /// Decoded buffer size, size after orientation, size after rotate.
    full: (usize, usize),
    after_o: (usize, usize),
    after_r: (usize, usize),
    straighten: Option<Straighten>,
    perspective: Option<Perspective>,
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
        let (sw, sh) = straighten.as_ref().map_or(after_r, |s| (s.ow, s.oh));
        let mut perspective = (g.vertical.abs() > PERSPECTIVE_EPS
            || g.horizontal.abs() > PERSPECTIVE_EPS)
            .then(|| Perspective::new(g.vertical, g.horizontal, sw, sh));
        let (iw, ih) = perspective.as_ref().map_or((sw, sh), |p| (p.ow, p.oh));
        if g.uncropped {
            // The bounding canvas, grown so that its offset to the kept picture is whole pixels.
            let even = |b: usize, i: usize| i + 2 * b.saturating_sub(i).div_ceil(2);
            let out = if let Some(p) = perspective.as_mut() {
                let (mut bw, mut bh) = p.bounds();
                if let Some(s) = &straighten {
                    let cap = after_r.0.max(after_r.1).saturating_mul(4).max(1);
                    let (rw, rh) = (after_r.0 as f32, after_r.1 as f32);
                    for (rx, ry) in [(0.0, 0.0), (rw, 0.0), (0.0, rh), (rw, rh)] {
                        let (dx, dy) = (rx - s.w / 2.0, ry - s.h / 2.0);
                        let sx = s.c * dx + s.s * dy + s.ow as f32 / 2.0;
                        let sy = -s.s * dx + s.c * dy + s.oh as f32 / 2.0;
                        let (hw, hh) = (p.w / 2.0, p.h / 2.0);
                        let (u, v) = ((sx - hw) / hw, (sy - hh) / hh);
                        let d = 1.0 + p.kx * u + p.ky * v;
                        if d > 0.1 {
                            bw = bw.max(((2.0 * (u / d).abs() * hw).ceil() as usize).min(cap));
                            bh = bh.max(((2.0 * (v / d).abs() * hh).ceil() as usize).min(cap));
                        }
                    }
                }
                (p.ow, p.oh) = (even(bw, iw), even(bh, ih));
                (p.ow, p.oh)
            } else if let Some(s) = straighten.as_mut() {
                let (bw, bh) = s.bounds();
                (s.ow, s.oh) = (even(bw, iw), even(bh, ih));
                (s.ow, s.oh)
            } else {
                after_r
            };
            return Self {
                turn_o,
                turn_r,
                flip_h: g.flip_h,
                flip_v: g.flip_v,
                full,
                after_o,
                after_r,
                straighten,
                perspective,
                origin: (0, 0),
                out,
            };
        }
        // v1 crop rounding (render.rs 873–880), in f64 on the rectified size.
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
            full,
            after_o,
            after_r,
            straighten,
            perspective,
            origin: (cx, cy),
            out: (cw, ch),
        }
    }

    /// No pixel moves: no turn, no flip, no straighten, no perspective, full crop.
    fn is_identity(&self) -> bool {
        self.turn_o == 0
            && self.turn_r == 0
            && !self.flip_h
            && !self.flip_v
            && self.straighten.is_none()
            && self.perspective.is_none()
            && self.origin == (0, 0)
            && self.out == self.after_r
    }

    /// Output pixel `(x, y)` → position in the decoded buffer, before the lens.
    fn unlensed(&self, x: f32, y: f32) -> (f32, f32) {
        let (mut x, mut y) = (x + self.origin.0 as f32, y + self.origin.1 as f32);
        if let Some(p) = &self.perspective {
            (x, y) = p.inverse(x, y);
        }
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

    /// Forward inverse of `unlensed`: position `(x, y)` on the lens-corrected picture → stage-5 output position.
    fn forward(&self, x: f32, y: f32) -> (f32, f32) {
        let (mut x, mut y) = turn_pos(self.turn_o, x, y, (self.full.0 as f32, self.full.1 as f32));
        (x, y) = turn_pos(
            self.turn_r,
            x,
            y,
            (self.after_o.0 as f32, self.after_o.1 as f32),
        );
        let size_r = (self.after_r.0 as f32, self.after_r.1 as f32);
        if self.flip_h {
            x = size_r.0 - 1.0 - x;
        }
        if self.flip_v {
            y = size_r.1 - 1.0 - y;
        }
        if let Some(s) = &self.straighten {
            let (dx, dy) = (x - s.w / 2.0, y - s.h / 2.0);
            (x, y) = (
                s.c * dx + s.s * dy + s.ow as f32 / 2.0,
                -s.s * dx + s.c * dy + s.oh as f32 / 2.0,
            );
        }
        if let Some(p) = &self.perspective {
            (x, y) = p.forward(x, y);
        }
        (x - self.origin.0 as f32, y - self.origin.1 as f32)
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

    /// The geometry chain alone, forward: position `(x, y)` on the lens-corrected picture (the decoded buffer's size
    /// and orientation) → pixel position in the stage-5 output. For a decoded position use `unmap`.
    pub fn map_forward(&self, x: f32, y: f32) -> (f32, f32) {
        self.plan.forward(x, y)
    }

    /// The inverse of `map`, lens included: position in the decoded buffer → pixel position in the stage-5 output
    /// (outside it when the crop cuts it off; NaN past the horizon of a strong perspective).
    pub fn unmap(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = match self.lens.as_ref() {
            Some(l) => l.unmap(x, y),
            None => (x, y),
        };
        self.plan.forward(x, y)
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
    let (rw, rh) = turned(turned((w, h), turn_o), turn_r);
    let straighten = (g.straighten.abs() > 0.01).then(|| Straighten::new(g.straighten, rw, rh));
    let (sw, sh) = straighten.as_ref().map_or((rw, rh), |s| (s.ow, s.oh));
    if g.vertical.abs() > PERSPECTIVE_EPS || g.horizontal.abs() > PERSPECTIVE_EPS {
        let p = Perspective::new(g.vertical, g.horizontal, sw, sh);
        let ur = (u - 0.5) * p.ow as f32 / (p.w / 2.0);
        let vr = (v - 0.5) * p.oh as f32 / (p.h / 2.0);
        let d = 1.0 - p.kx * ur - p.ky * vr;
        if d > 1e-6 {
            (u, v) = ((ur / d) * 0.5 + 0.5, (vr / d) * 0.5 + 0.5);
        }
    }
    if let Some(s) = straighten {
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

/// Catmull-Rom weights of the pixels −1, 0, 1, 2 at the fraction `t`; exactly 0, 1, 0, 0 at `t = 0`.
fn catmull_rom(t: f32) -> [f32; 4] {
    [
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    ]
}

/// The stage-5 sample at `(x, y)`: Catmull-Rom over 4 × 4 pixels (indices clamped to the frame), each channel then
/// kept within the four pixels around the position, so an edge gets no halo (S02 §3.9). A whole-pixel position
/// gives that pixel's value for finite input. `fs_geo` in preview.wgsl is the same code.
// proven: `c` runs over the three channels; every other index is a constant into a [_; 4].
#[allow(clippy::indexing_slicing)]
pub(crate) fn bicubic(f: &Frame32, x: f32, y: f32) -> [f32; 3] {
    let (wm, hm) = (f.w as i64 - 1, f.h as i64 - 1);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (wx, wy) = (catmull_rom(x - x0 as f32), catmull_rom(y - y0 as f32));
    let start = |dy: i64| y0.saturating_add(dy).clamp(0, hm) as usize * f.w;
    // Away from the left and right edge the rows are read in place; that halves the time.
    let row = |dy: i64| -> Option<&[[f32; 3]; 4]> {
        let from = start(dy) + usize::try_from(x0.checked_sub(1)?).ok()?;
        f.px.get(from..from.checked_add(4)?)?.try_into().ok()
    };
    let near = (x0.saturating_add(2) <= wm)
        .then(|| Some([row(-1)?, row(0)?, row(1)?, row(2)?]))
        .flatten();
    let copy;
    let r = match near {
        Some(r) => r,
        None => {
            copy = [-1, 0, 1, 2].map(|dy| {
                [-1, 0, 1, 2].map(|dx| {
                    let i = start(dy) + x0.saturating_add(dx).clamp(0, wm) as usize;
                    f.px.get(i).copied().unwrap_or([0.0; 3])
                })
            });
            [&copy[0], &copy[1], &copy[2], &copy[3]]
        }
    };
    let mut out = [0.0f32; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let across = |p: &[[f32; 3]; 4]| {
            p[0][c] * wx[0] + p[1][c] * wx[1] + p[2][c] * wx[2] + p[3][c] * wx[3]
        };
        let v = across(r[0]) * wy[0]
            + across(r[1]) * wy[1]
            + across(r[2]) * wy[2]
            + across(r[3]) * wy[3];
        let (a, b, d, e) = (r[1][1][c], r[1][2][c], r[2][1][c], r[2][2][c]);
        // Not `f32::clamp`: it panics on NaN bounds.
        *o = v.max(a.min(b).min(d.min(e))).min(a.max(b).max(d.max(e)));
    }
    out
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
            *out = bicubic(&f, sx, sy);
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

/// Longest side > `max` → `Triangle` filter to fit, on the float frame in linear light (S02 §3.9); else unchanged.
/// Values are clamped to 0..1 first, so the small picture is the average of what the full-size one shows.
pub fn resize(mut f: Frame32, max: u32) -> Frame32 {
    if f.w == 0 || f.h == 0 || f.w.max(f.h) as u64 <= max as u64 {
        return f;
    }
    // Formulas, not the tables: 16-bit files are made from this frame too. In place: a copy is 290 MB at 24 MP.
    let on = |px: &mut [[f32; 3]], curve: fn(f32) -> f32| {
        px.par_iter_mut()
            .for_each(|c| *c = c.map(|v| curve(v.clamp(0.0, 1.0))));
    };
    on(&mut f.px, srgb_decode);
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
    on(&mut px, srgb_encode);
    Frame32 { px, w: nw, h: nh }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Output → decoded → output, lens included, comes back within half a pixel.
    #[test]
    fn retouch_unmap_round_trips_through_lens_and_geometry() {
        let full = (6000, 4000);
        let barrel = [1.0, 0.99, 0.965, 0.93, 0.9];
        let pincushion = [1.0, 1.01, 1.03, 1.06];
        let turned = Geometry {
            rotate: 90,
            straighten: 7.5,
            flip_h: true,
            crop: [0.1, 0.2, 0.6, 0.5],
            vertical: 20.0,
            ..Default::default()
        };
        let uncropped = Geometry {
            uncropped: true,
            ..turned
        };
        for g in [Geometry::default(), turned, uncropped] {
            for knots in [None, Some(&barrel[..]), Some(&pincushion[..])] {
                for orientation in [1, 6] {
                    let m = Mapper::new(&g, orientation, knots, full);
                    let (ow, oh) = output_size(&g, orientation, full);
                    for i in 0..=8 {
                        for j in 0..=8 {
                            let (x, y) = (
                                i as f32 / 8.0 * (ow - 1) as f32,
                                j as f32 / 8.0 * (oh - 1) as f32,
                            );
                            let ((sx, sy), inside) = m.map_inside(x, y);
                            if !inside {
                                continue;
                            }
                            let (bx, by) = m.unmap(sx, sy);
                            let off = (bx - x).hypot(by - y);
                            assert!(off < 0.5, "{g:?} {orientation}: {x},{y} off by {off}");
                        }
                    }
                }
            }
        }
    }
}
