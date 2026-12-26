// SPDX-License-Identifier: GPL-3.0-or-later
//! Lens distortion correction from the camera's own data. Sony writes per-shot correction knots
//! in the ARW (SubIFD tag 0x7037 `DistortionCorrParams`): `n` values over the radius from the
//! centre (0) to the corner (1), each a scale `1 + v / 2^14`. The camera's JPEG is corrected with
//! them; without this, renders look more barrel-shaped ("fisheye") than the camera preview.
//! `in_use` puts the photo's manual amount over them, for lenses without knots (rawflow's own formula).
//! Interpretation follows darktable's embedded-metadata lens correction (GPL-3.0, src/iop/lens.cc).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::borrow::Cow;

/// Correction knots (radius scale factors), or None when the file has none or all are zero.
pub fn sony_distortion(b: &[u8]) -> Option<Vec<f32>> {
    let t = crate::tiff::Tiff::new(b)?;
    for sub in t.sub_ifds() {
        let Some((ty, count, f)) = t.entry(sub, 0x7037) else {
            continue;
        };
        if ty != 8 || !(2..=17).contains(&count) {
            continue; // SSHORT[count]
        }
        let off = t.u32(f)? as usize; // > 4 bytes: stored at an offset
        let v: Vec<i16> = (0..count as usize)
            .filter_map(|i| t.u16(off + 2 * i).map(|x| x as i16))
            .collect();
        let n = *v.first()? as usize;
        if n < 2 || n >= v.len() {
            return None;
        }
        let vals = v.get(1..=n)?;
        if vals.iter().all(|&x| x == 0) {
            return None;
        }
        return Some(vals.iter().map(|&x| 1.0 + x as f32 / 16384.0).collect());
    }
    None
}

/// Did the camera correct distortion in its own JPEG? Sony maker-note 0x2013
/// `DistortionCorrectionSetting`: 0 off, 2 auto (the 16-50 kit lens forces auto).
pub fn camera_corrects(b: &[u8]) -> bool {
    let Some(t) = crate::tiff::Tiff::new(b) else {
        return false;
    };
    t.sony_makernote()
        .and_then(|mn| t.entry(mn, 0x2013))
        .and_then(|(_, _, f)| t.u32(f))
        .is_some_and(|v| v != 0)
}

/// Knots to apply for this ARW: the camera's own, only when the camera corrected its JPEG,
/// so rawflow's geometry matches the camera preview the owner compares against.
pub fn knots_for(b: &[u8]) -> Option<Vec<f32>> {
    camera_corrects(b).then(|| sony_distortion(b)).flatten()
}

/// Scale factor at normalised radius `r` (0 centre, 1 corner), linear between knots.
fn factor(k: &[f32], r: f32) -> f32 {
    let t = r.clamp(0.0, 1.0) * k.len().saturating_sub(1) as f32;
    let i = (t as usize).min(k.len().saturating_sub(2));
    match (k.get(i), k.get(i + 1)) {
        (Some(&a), Some(&b)) => a + (b - a) * (t - i as f32),
        _ => 1.0,
    }
}

/// How far `optics.distortion_amount` 100 moves the corner, as a share of its radius.
const MANUAL: f32 = 0.25;
/// Steps of the curve `in_use` makes; between knots it is straight, here under 0.05 px off on a 6000 px photo.
const STEPS: usize = 128;

/// The knots to draw a `w × h` decode with (S02 §3.9): the camera's when `optics.distortion` is on, with the photo's
/// `optics.distortion_amount` on top. Amount 0 gives the camera's own back; `None` = no lens step.
///
/// The manual curve is `m(t) = 1/(1 + k·t²)` for a positive amount (straightens lines that bulge outward) and
/// `1 + |k|·t²` for a negative one, on the picture the camera's knots make: `f(t) = m(t)·camera(t·m(t))`. The knots hold
/// `s·f(s·r)`, `s` being the scale at which the frame just fills, so `Undistort` finds nothing left to zoom and never
/// reads the curve past its last knot.
pub fn in_use<'a>(
    camera: Option<&'a [f32]>,
    p: &crate::look::Params,
    (w, h): (usize, usize),
) -> Option<Cow<'a, [f32]>> {
    let camera = camera.filter(|_| p.distortion);
    if p.distortion_amount == 0.0 {
        return camera.map(Cow::Borrowed);
    }
    let k = MANUAL * p.distortion_amount / 100.0;
    let f = |t: f32| {
        let m = if k > 0.0 {
            1.0 / (1.0 + k * t * t)
        } else {
            1.0 - k * t * t
        };
        m * camera.map_or(1.0, |c| factor(c, t * m))
    };
    // The frame's edge runs from the middle of the long sides to the corner.
    let near = w.min(h) as f32 / (w as f32).hypot(h as f32);
    let fits = |s: f32| (0..=64).all(|i| s * f(s * (near + (1.0 - near) * i as f32 / 64.0)) <= 1.0);
    let (mut s, mut hi) = (0.25f32, 2.0f32);
    for _ in 0..24 {
        let mid = (s + hi) / 2.0;
        if fits(mid) {
            s = mid;
        } else {
            hi = mid;
        }
    }
    Some(
        (0..=STEPS)
            .map(|i| s * f(s * i as f32 / STEPS as f32))
            .collect(),
    )
}

/// The undistortion mapping on coordinates: output pixel position → source position (see
/// `undistort`). Built once per image size and knots; the zoom needs a scan of the frame edge.
pub(crate) struct Undistort<'a> {
    k: &'a [f32],
    cx: f32,
    cy: f32,
    rmax: f32,
    zoom: f32,
}

impl<'a> Undistort<'a> {
    /// `None` when there are fewer than two knots (no curve to interpolate).
    pub(crate) fn new(k: &'a [f32], w: f32, h: f32) -> Option<Self> {
        if k.len() < 2 {
            return None;
        }
        let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
        let rmax = (cx * cx + cy * cy).sqrt();
        // Largest source/target ratio along the frame edge → zoom so the edge lands on the sensor edge.
        let edge = |x: f32, y: f32| {
            let (dx, dy) = (x - cx, y - cy);
            let r = (dx * dx + dy * dy).sqrt() / rmax;
            let f = factor(k, r);
            ((dx * f).abs() / cx.max(1.0)).max((dy * f).abs() / cy.max(1.0))
        };
        let mut over = 0.0f32;
        for i in 0..=64 {
            let t = i as f32 / 64.0;
            for (x, y) in [
                (t * (w - 1.0), 0.0),
                (t * (w - 1.0), h - 1.0),
                (0.0, t * (h - 1.0)),
                (w - 1.0, t * (h - 1.0)),
            ] {
                over = over.max(edge(x, y));
            }
        }
        // Degenerate knots or a 1×1 frame: no lens rather than NaN positions.
        if rmax == 0.0 || !over.is_normal() {
            return None;
        }
        Some(Self {
            k,
            cx,
            cy,
            rmax,
            zoom: 1.0 / over,
        })
    }

    /// Source position for the output pixel at `(x, y)`.
    pub(crate) fn map(&self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = ((x - self.cx) * self.zoom, (y - self.cy) * self.zoom);
        let f = factor(self.k, (dx * dx + dy * dy).sqrt() / self.rmax);
        (self.cx + dx * f, self.cy + dy * f)
    }

    /// Output position for the source position `(x, y)`: the inverse of `map`. The mapping is radial, so only the
    /// radius `t` with `t · factor(t) = s` is searched; each round leaves at most about 3/4 of the error, with a camera's
    /// knots and the largest manual amount together.
    pub(crate) fn unmap(&self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = (x - self.cx, y - self.cy);
        let s = (dx * dx + dy * dy).sqrt() / self.rmax;
        let mut f = factor(self.k, s);
        for _ in 0..60 {
            f = factor(self.k, s / f);
        }
        let k = f * self.zoom;
        (self.cx + dx / k, self.cy + dy / k)
    }

    /// Largest `|map(p) − p|` over the image. The mapping is radial, so the displacement at
    /// radius `r` is `r·|zoom·f − 1|`; `f` is linear between knots, which makes it a quadratic
    /// per knot segment: its extremes are at the segment ends or at the vertex.
    fn max_shift(&self) -> f32 {
        let (zoom, scale) = (self.zoom as f64, self.rmax as f64 / self.zoom as f64);
        let segs = self.k.len().saturating_sub(1);
        let mut t_break = vec![0.0f64];
        t_break.extend(
            (1..=segs)
                .map(|j| j as f64 / segs as f64)
                .filter(|&t| t < zoom),
        );
        t_break.push(zoom);
        let f = |t: f64| factor(self.k, t as f32) as f64;
        let q = |t: f64, f: f64| (t * (zoom * f - 1.0) * scale).abs();
        let mut best = 0.0f64;
        for pair in t_break.windows(2) {
            let (&ta, &tb) = match (pair.first(), pair.get(1)) {
                (Some(a), Some(b)) if b > a => (a, b),
                _ => continue,
            };
            let (fa, fb) = (f(ta), f(tb));
            let s = (fb - fa) / (tb - ta);
            best = best.max(q(ta, fa)).max(q(tb, fb));
            let (alpha, beta) = (zoom * s, (zoom * fa - 1.0) + ta * zoom * s);
            if alpha != 0.0 {
                let u = -beta / (2.0 * alpha);
                if u > 0.0 && u < tb - ta {
                    best = best.max(q(ta + u, fa + s * u));
                }
            }
        }
        best as f32
    }
}

/// The largest displacement in pixels that the knots cause anywhere in a `w × h` image
/// (S02 §3.13); 0 without knots.
pub fn max_shift(knots: Option<&[f32]>, w: usize, h: usize) -> f32 {
    knots
        .and_then(|k| Undistort::new(k, w as f32, h as f32))
        .map_or(0.0, |u| u.max_shift())
}

/// Undistort: each output pixel at radius r samples the source at r · factor(r) (about the
/// image centre, radius normalised to the half diagonal). Then the result is scaled so the frame
/// edge just touches the sensor edge, as the camera does: barrel correction zooms out (keeps
/// the full field), pincushion correction zooms in (no empty borders). Checked against the
/// camera's JPEG in `lens_vs_camera`.
pub fn undistort(img: &image::RgbImage, k: &[f32]) -> image::RgbImage {
    let Some(u) = Undistort::new(k, img.width() as f32, img.height() as f32) else {
        return img.clone();
    };
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let (sx, sy) = u.map(x as f32, y as f32);
        image::Rgb(crate::render::bilinear(img, sx, sy))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn factor_interpolates_and_identity_is_identity() {
        let k = [1.0, 0.9, 0.8];
        assert_eq!(factor(&k, 0.0), 1.0);
        assert!((factor(&k, 0.75) - 0.85).abs() < 1e-6);
        let img =
            image::RgbImage::from_fn(20, 10, |x, y| image::Rgb([x as u8 * 10, y as u8 * 20, 7]));
        assert_eq!(undistort(&img, &[1.0, 1.0]), img);
    }

    #[test]
    fn pincushion_knots_zoom_in_to_avoid_borders() {
        // Factors > 1 sample outside the frame at the corners; the zoom keeps every pixel inside.
        let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 100, 50]));
        let out = undistort(&img, &[1.0, 1.05, 1.1]);
        assert!(out.pixels().all(|p| p.0 == [200, 100, 50]));
    }

    /// S02-A72: every amount, alone and over a camera's knots, on and off, keeps each edge position on the photo and
    /// reaches the photo's edge, folds nothing over, and `unmap` finds the way back.
    #[test]
    fn s02_a72_manual_distortion_fills_the_frame() {
        let cameras: [Option<&[f32]>; 4] = [
            None,
            Some(&[1.0, 0.99, 0.965, 0.93, 0.9]),
            Some(&[1.0, 1.01, 1.03, 1.06]),
            Some(&[1.0, 0.97, 0.98, 1.03]),
        ];
        for (w, h) in [(6000, 4000), (4000, 6000), (3000, 3000), (6000, 2000)] {
            for camera in cameras {
                for distortion in [true, false] {
                    for amount in (-100..=100).step_by(20) {
                        let p = crate::look::Params {
                            distortion,
                            distortion_amount: amount as f32,
                            ..Default::default()
                        };
                        let what = format!("{w}x{h} {camera:?} {distortion} {amount}");
                        let knots = in_use(camera, &p, (w, h));
                        if amount == 0 {
                            assert_eq!(knots.as_deref(), camera.filter(|_| distortion), "{what}");
                            continue;
                        }
                        let (wf, hf) = (w as f32, h as f32);
                        let u = Undistort::new(knots.as_deref().unwrap(), wf, hf).unwrap();
                        let (mut reach, mut out) = (0.0f32, 0.0f32);
                        for i in 0..=100 {
                            let t = i as f32 / 100.0;
                            for (x, y) in [(t * (wf - 1.0), 0.0), (0.0, t * (hf - 1.0))] {
                                let (sx, sy) = u.map(x, y);
                                let at = ((sx - u.cx).abs() / u.cx).max((sy - u.cy).abs() / u.cy);
                                reach = reach.max(at);
                                out = out.max(-sx).max(-sy);
                                let (bx, by) = u.unmap(sx, sy);
                                assert!((bx - x).hypot(by - y) < 0.5, "{what}: {x},{y}");
                            }
                        }
                        assert!(out < 0.1, "{what}: {out} px off the photo");
                        assert!(reach > 0.999, "{what}: reaches {reach}");
                        // From the centre to the corner the source moves outward all the way.
                        let radius = |i: usize| {
                            let t = i as f32 / 200.0;
                            let (x, y) = u.map(u.cx * (1.0 + t), u.cy * (1.0 + t));
                            (x - u.cx).hypot(y - u.cy)
                        };
                        assert!((0..200).all(|i| radius(i + 1) > radius(i)), "{what}");
                    }
                }
            }
        }
        // Positive pulls the corners out: the source of the corner is nearer the centre than the scale alone puts it.
        let p = |a| crate::look::Params {
            distortion_amount: a,
            ..Default::default()
        };
        let bend = |a| {
            let k = in_use(None, &p(a), (6000, 4000)).unwrap();
            k[STEPS] / k[0]
        };
        assert!(bend(100.0) < 0.85 && bend(-100.0) > 1.15);
    }
}

/// Alignment check against the camera's corrected JPEG preview: NCC of edge maps for the
/// uncorrected render, the correction as implemented, and its inverse.
/// `RAWFLOW_SAMPLES="a.ARW …" cargo test -p rawflow-core --release lens_vs_camera -- --ignored --nocapture`
#[test]
#[ignore]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
fn lens_vs_camera() {
    use std::path::Path;
    let edges = |img: &image::RgbImage| -> Vec<f32> {
        let g = image::imageops::grayscale(img);
        let (w, h) = g.dimensions();
        let mut v = Vec::new();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let p = |a: u32, b: u32| g.get_pixel(a, b).0[0] as f32;
                v.push((p(x + 1, y) - p(x - 1, y)).hypot(p(x, y + 1) - p(x, y - 1)));
            }
        }
        v
    };
    let ncc = |a: &[f32], b: &[f32]| {
        let n = a.len() as f32;
        let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
        let (mut ab, mut aa, mut bb) = (0f32, 0f32, 0f32);
        for (x, y) in a.iter().zip(b) {
            ab += (x - ma) * (y - mb);
            aa += (x - ma).powi(2);
            bb += (y - mb).powi(2);
        }
        ab / (aa * bb).sqrt()
    };
    let look = crate::render::Look {
        preset: crate::presets::find("true-natural").unwrap().preset,
        lut: None,
    };
    for p in std::env::var("RAWFLOW_SAMPLES").unwrap().split_whitespace() {
        let buf = std::fs::read(p).unwrap();
        let Some(k) = sony_distortion(&buf) else {
            continue;
        };
        let (_, pv) = crate::auto::read_facts(Path::new(p)).unwrap();
        let pv = pv.unwrap().to_rgb8();
        let out = std::env::temp_dir().join("lens_check.jpg");
        crate::render::render(
            Path::new(p),
            &look,
            &Default::default(),
            &out,
            Some(pv.width()),
            1,
        )
        .unwrap();
        let r = image::open(&out).unwrap().to_rgb8();
        let r = image::imageops::resize(
            &r,
            pv.width(),
            pv.height(),
            image::imageops::FilterType::Triangle,
        );
        let inv: Vec<f32> = k.iter().map(|f| 1.0 / f).collect();
        let e = edges(&pv);
        let s = |img: &image::RgbImage| ncc(&edges(img), &e);
        let zoomed = |img: &image::RgbImage, z: f32| {
            let (w, h) = (img.width() as f32, img.height() as f32);
            image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
                let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
                image::Rgb(crate::render::bilinear(
                    img,
                    cx + (x as f32 - cx) / z,
                    cy + (y as f32 - cy) / z,
                ))
            })
        };
        let c = undistort(&r, &k);
        let best = |img: &image::RgbImage| {
            (930..=1030)
                .step_by(5)
                .map(|z| (z, s(&zoomed(img, z as f32 / 1000.0))))
                .fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a })
        };
        println!("  best zoom: none {:?}  corrected {:?}", best(&r), best(&c));
        println!(
            "{p}: corner {:+.3}  none {:.3}  corrected {:.3}  inverse {:.3}",
            k[k.len() - 1] - 1.0,
            s(&r),
            s(&undistort(&r, &k)),
            s(&undistort(&r, &inv))
        );
    }
}
