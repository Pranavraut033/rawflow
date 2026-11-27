// SPDX-License-Identifier: GPL-3.0-or-later
//! RAW → JPEG pipeline, SPEC §3a order:
//! rawler linear develop (demosaic, as-shot WB, cam→linear sRGB)
//! → **scene-linear**: highlight fade, exposure (auto + preset + edit), WB shift, tone regions,
//!   saturation/vibrance, HSL, monochrome
//! → sigmoid tone curve (contrast, skew, partial hue preservation) → sRGB encode
//! → **display**: clarity, `.cube` LUT × strength, split tone, fade, vignette, grain
//! → lens distortion (camera's knots) → orientation, rotate, straighten, crop, resize
//! → JPEG q90 (+ EXIF).
//! Slider maths are our own simple formulas (not ported from darktable or RapidRAW).

use crate::look::{resolve, EditDoc, Geometry, Params, Preset};
use crate::lut::Lut;
use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use rayon::prelude::*;
use serde::Serialize;
use std::path::Path;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// A preset ready to render: parsed JSON plus its loaded LUT.
#[derive(Debug, Clone)]
pub struct Look {
    pub preset: Preset,
    pub lut: Option<Lut>,
}

#[derive(Debug, Serialize)]
pub struct RenderInfo {
    pub width: u32,
    pub height: u32,
    pub auto_ev: f32,
    pub total_ev: f32,
    pub orientation: u16,
    /// EV added to the subject (people) by the automatic lift; 0 = none.
    pub subject_ev: f32,
}

/// Render one ARW to a JPEG at `out` (written to a temp file, then renamed).
/// `seed` makes grain identical between re-exports of the same photo.
pub fn render(
    arw: &Path,
    look: &Look,
    edit: &EditDoc,
    out: &Path,
    max_size: Option<u32>,
    seed: u64,
) -> Result<RenderInfo, Error> {
    let src = RawSource::new(arw)?;
    let dec = rawler::get_decoder(&src)?;
    let params = RawDecodeParams::default();
    let raw = dec.raw_image(&src, &params, false)?;
    // rawler's RawImage.orientation is not set for Sony; EXIF is (spikes.md S1).
    let orientation = dec
        .raw_metadata(&src, &params)?
        .exif
        .orientation
        .unwrap_or(1);
    let linear = RawDevelop::new_with(&[
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::CropActiveArea,
        ProcessingStep::WhiteBalance,
        ProcessingStep::Calibrate,
        ProcessingStep::CropDefault,
    ]);
    let Intermediate::ThreeColor(mut img) = linear.develop_intermediate(&raw)? else {
        return Err("expected a 3-colour image".into());
    };
    drop(raw);
    let (w, h) = (img.dim().w, img.dim().h);
    let mut p = resolve(&look.preset, edit);
    p.wb_auto = wb_assist(&img.data, p.auto_wb);
    let auto_ev = auto_exposure_ev(&img.data) + p.exposure_target_ev;
    let total_ev = auto_ev + p.exposure_ev;
    let subject = subject_mask(
        &img.data,
        w,
        h,
        (auto_ev + p.exposure_ev).exp2(),
        p.subject_lift,
    );
    let subject_ev = subject.as_ref().map_or(0.0, |s| s.1);
    let mut out_img = develop(
        &mut img.data,
        w,
        h,
        auto_ev,
        &p,
        look.lut.as_ref(),
        seed,
        subject.as_ref().map(|(m, e)| (m.as_slice(), *e)),
    );
    drop(img);
    // Lens distortion, with the camera's own knots, when the camera corrected its JPEG.
    if let Some(k) = crate::lens::knots_for(src.buf()) {
        out_img = crate::lens::undistort(&out_img, &k);
    }

    out_img = match orientation {
        3 => image::imageops::rotate180(&out_img),
        6 => image::imageops::rotate90(&out_img),
        8 => image::imageops::rotate270(&out_img),
        _ => out_img,
    };
    out_img = apply_geometry(out_img, &p.geometry);
    if let Some(m) = max_size {
        if out_img.width().max(out_img.height()) > m {
            out_img = image::DynamicImage::ImageRgb8(out_img)
                .resize(m, m, image::imageops::FilterType::Triangle)
                .into_rgb8();
        }
    }
    let (ow, oh) = out_img.dimensions();
    let tmp = out.with_extension("jpg.tmp");
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 90).encode(
        &out_img,
        ow as u16,
        oh as u16,
        jpeg_encoder::ColorType::Rgb,
    )?;
    let jpeg = crate::exif::with_exif(&jpeg, arw, ow, oh).unwrap_or(jpeg); // ponytail: EXIF is best effort
    std::fs::write(&tmp, &jpeg)?;
    std::fs::rename(&tmp, out)?;
    Ok(RenderInfo {
        width: ow,
        height: oh,
        auto_ev,
        total_ev,
        orientation,
        subject_ev,
    })
}

/// Everything between the linear image and 8-bit output. Pure function of its inputs, so the
/// golden tests can drive it with a synthetic chart. `px` is reused as scratch space.
#[allow(clippy::too_many_arguments)] // ponytail: one call site + golden tests; a struct would only rename the list
pub fn develop(
    px: &mut [[f32; 3]],
    w: usize,
    h: usize,
    auto_ev: f32,
    p: &Params,
    lut: Option<&Lut>,
    seed: u64,
    subject: Option<(&[f32], f32)>,
) -> image::RgbImage {
    let gain = (auto_ev + p.exposure_ev).exp2();
    let wb = wb_gains(p.temp, p.tint);
    let wb: [f32; 3] = std::array::from_fn(|i| wb[i] * p.wb_auto.map_or(1.0, |a| a[i]));
    let curve = Sigmoid::new(p.contrast, p.skew);
    let hsl_on = p.hsl.iter().any(|a| a.iter().any(|&v| v != 0.0));

    // Scene-linear → display-encoded, in place.
    px.par_iter_mut().enumerate().for_each(|(i, c)| {
        let mut v = desaturate_highlights(c.map(|x| x.max(0.0)));
        // Subject lift: extra EV only where the (feathered) person mask is.
        let lift = match subject {
            Some((mask, ev)) => {
                let (u, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                ev * crate::subject::sample(mask, u, y)
            }
            None => 0.0,
        };
        let g = gain * lift.exp2();
        v = std::array::from_fn(|i| v[i] * g * wb[i]);
        if lift > 0.0 {
            // Brightening reads as paler; give lifted skin back some colour (+15% per EV).
            let l = luma(&v);
            v = v.map(|c| (l + (c - l) * (1.0 + 0.15 * lift)).max(0.0));
        }
        v = tone_regions(v, p);
        v = sat_vibrance(v, p.saturation, p.vibrance);
        if hsl_on {
            v = hsl(v, &p.hsl);
        }
        if p.mono > 0.0 {
            let m = 0.35 * v[0] + 0.5 * v[1] + 0.15 * v[2];
            v = v.map(|c| c + (m - c) * p.mono);
        }
        *c = curve.apply_rgb(v).map(srgb_encode);
    });

    if p.clarity != 0.0 {
        clarity(px, w, h, p.clarity);
    }

    let lut_s = p.lut_strength.clamp(0.0, 1.5);
    let split = split_colours(&p.split);
    let fade = (p.fade / 100.0 * 0.15).clamp(0.0, 0.15);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let grain_size = if p.grain_size > 0.0 {
        p.grain_size
    } else {
        1.0
    };
    let mut out = vec![0u8; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut v = px[y * w + x];
            if let (Some(l), true) = (lut, lut_s > 0.0) {
                let t = l.apply(v.map(|c| c.clamp(0.0, 1.0)));
                v = std::array::from_fn(|i| v[i] + (t[i] - v[i]) * lut_s);
            }
            if let Some((sh, hi, bal)) = split {
                let l = luma(&v).clamp(0.0, 1.0);
                let ws = (1.0 - l).powi(2) * (1.0 - bal).clamp(0.0, 2.0);
                let wh = l.powi(2) * (1.0 + bal).clamp(0.0, 2.0);
                v = std::array::from_fn(|i| v[i] + sh[i] * ws + hi[i] * wh);
            }
            if fade > 0.0 {
                v = v.map(|c| fade + c * (1.0 - fade));
            }
            if p.vignette != 0.0 {
                let r2 = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)) / (cx * cx + cy * cy);
                let k = (1.0 + p.vignette / 100.0 * 0.6 * r2 * r2.sqrt()).max(0.0);
                v = v.map(|c| c * k);
            }
            if p.grain_amount > 0.0 {
                let n = noise(
                    seed,
                    (x as f32 / grain_size) as u32,
                    (y as f32 / grain_size) as u32,
                );
                let l = luma(&v).clamp(0.0, 1.0);
                let a = p.grain_amount / 100.0 * 0.08 * 4.0 * l * (1.0 - l);
                v = v.map(|c| c + n * a);
            }
            for i in 0..3 {
                row[x * 3 + i] = to_u8(v[i]);
            }
        }
    });
    image::RgbImage::from_raw(w as u32, h as u32, out).expect("buffer size")
}

/// Feathered person mask for this photo + the stored lift EV, if lift is on and the model is here.
/// The EV is decided once by `look auto` (and shown in the reason); render only finds the mask.
#[cfg(feature = "clip")]
fn subject_mask(
    px: &[[f32; 3]],
    w: usize,
    h: usize,
    gain: f32,
    ev: f32,
) -> Option<(Vec<f32>, f32)> {
    use crate::subject::{self, SIZE};
    if ev <= 0.0 || !subject::model_present() {
        return None;
    }
    let small = image::RgbImage::from_fn(SIZE as u32, SIZE as u32, |x, y| {
        let c =
            px[(y as usize * h / SIZE) * w + x as usize * w / SIZE].map(|v| (v * gain).max(0.0));
        image::Rgb(c.map(|v| to_u8(srgb_encode(v.min(1.0)))))
    });
    // One model per worker thread: loading it per photo made a 259-photo run take 25 min.
    thread_local! {
        static MODEL: std::cell::RefCell<Option<subject::SubjectModel>> = const { std::cell::RefCell::new(None) };
    }
    let mask = MODEL.with(|m| {
        let mut m = m.borrow_mut();
        if m.is_none() {
            *m = subject::SubjectModel::load().ok();
        }
        m.as_mut()?.mask(&small).ok()
    })?;
    // Edge-aware refinement on a finer grid, guided by the image's own (perceptual) luminance.
    let n = subject::REFINED;
    let guide: Vec<f32> = (0..n * n)
        .map(|k| {
            let (x, y) = ((k % n) * w / n, (k / n) * h / n);
            (luma(&px[y * w + x]) * gain).clamp(0.0, 1.0).sqrt()
        })
        .collect();
    let up: Vec<f32> = (0..n * n)
        .map(|k| {
            let (u, v) = (
                (k % n) as f32 / (n - 1) as f32,
                (k / n) as f32 / (n - 1) as f32,
            );
            subject::sample(&mask, u, v)
        })
        .collect();
    Some((subject::refine(&up, &guide, n), ev))
}

#[cfg(not(feature = "clip"))]
fn subject_mask(_: &[[f32; 3]], _: usize, _: usize, _: f32, _: f32) -> Option<(Vec<f32>, f32)> {
    None
}

fn luma(p: &[f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Blown areas keep the WB tint of the unclipped channels (pink/magenta skies). Fade pixels
/// whose brightest channel is near sensor clip toward neutral. ponytail: not a reconstruction.
fn desaturate_highlights(p: [f32; 3]) -> [f32; 3] {
    let m = p[0].max(p[1]).max(p[2]);
    let t = ((m - 0.75) / 0.25).clamp(0.0, 1.0);
    if t == 0.0 {
        return p;
    }
    let t = t * t * (3.0 - 2.0 * t);
    let l = luma(&p).max(m * 0.9);
    p.map(|c| c + (l - c) * t)
}

/// Grey-edge white-balance estimate (van de Weijer et al. 2007): the average edge difference
/// should be neutral. Returns per-channel gains (luminance-preserving) or None.
/// `Assist`: apply half the correction, only when it is mild (≤ 15% per channel).
/// `Full`: apply it, limited to about ±20%. `Off`: as shot.
fn wb_assist(px: &[[f32; 3]], mode: crate::look::AutoWb) -> Option<[f32; 3]> {
    use crate::look::AutoWb;
    if mode == AutoWb::Off || px.len() < 64 {
        return None;
    }
    let step = 7; // subsample
    let mut e = [0f64; 3];
    for w in px.windows(2).step_by(step) {
        let (a, b) = (w[0], w[1]);
        if a.iter()
            .chain(b.iter())
            .any(|&c| !(0.002..0.95).contains(&c))
        {
            continue; // skip clipped and near-black pixels
        }
        for c in 0..3 {
            e[c] += ((a[c] - b[c]).abs() as f64).powi(2);
        }
    }
    if e.iter().any(|&v| v <= 0.0) {
        return None;
    }
    let e = e.map(|v| v.sqrt());
    let mean = (e[0] + e[1] + e[2]) / 3.0;
    let mut g: [f32; 3] = std::array::from_fn(|c| (mean / e[c]) as f32);
    let l = luma(&g);
    g = g.map(|x| x / l);
    let dev = g.iter().map(|x| (x - 1.0).abs()).fold(0f32, f32::max);
    match mode {
        AutoWb::Assist if dev <= 0.15 => Some(g.map(|x| x.sqrt())), // half the correction, in log terms
        AutoWb::Assist => None,
        _ => Some(g.map(|x| x.clamp(0.8, 1.25))), // ±40% turned a teal-walled room cyan (DSC01406)
    }
}

/// Temp warms (R up, B down), tint +ve goes magenta (G down); normalised to keep luminance.
fn wb_gains(temp: f32, tint: f32) -> [f32; 3] {
    let g = [
        (temp / 100.0 * 0.35).exp2(),
        (-tint / 100.0 * 0.25).exp2(),
        (-temp / 100.0 * 0.35).exp2(),
    ];
    let l = luma(&g);
    g.map(|x| x / l)
}

fn bump(z: f32, c: f32, s: f32) -> f32 {
    (-((z - c) / s).powi(2)).exp()
}

/// Highlights/shadows/whites/blacks as luminance-zoned exposure (EV) in log2(L/0.18) space.
fn tone_regions(v: [f32; 3], p: &Params) -> [f32; 3] {
    if p.highlights == 0.0 && p.shadows == 0.0 && p.whites == 0.0 && p.blacks == 0.0 {
        return v;
    }
    let z = (luma(&v).max(1e-6) / 0.18).log2();
    let ev = (p.shadows * bump(z, -2.0, 1.5) + p.highlights * bump(z, 1.5, 1.2)) * 0.015
        + (p.blacks * bump(z, -4.5, 1.5) + p.whites * bump(z, 2.8, 1.0)) * 0.01;
    let k = ev.exp2();
    v.map(|c| c * k)
}

fn sat_vibrance(v: [f32; 3], sat: f32, vib: f32) -> [f32; 3] {
    if sat == 0.0 && vib == 0.0 {
        return v;
    }
    let l = luma(&v);
    let mx = v[0].max(v[1]).max(v[2]);
    let cur = if mx > 1e-6 {
        (mx - v[0].min(v[1]).min(v[2])) / mx
    } else {
        0.0
    };
    let f = (1.0 + sat / 100.0) * (1.0 + vib / 100.0 * (1.0 - cur));
    v.map(|c| (l + (c - l) * f).max(0.0))
}

const HUE_CENTRES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0];

/// Per-hue shifts with triangular weights between neighbouring centres.
/// h: ±100 → ±30°, s: ±100 → ×0..2, l: ±100 → ±1 EV scaled by the pixel's saturation.
fn hsl(v: [f32; 3], adj: &[[f32; 3]; 8]) -> [f32; 3] {
    let mx = v[0].max(v[1]).max(v[2]);
    let mn = v[0].min(v[1]).min(v[2]);
    if mx <= 1e-6 || mx - mn <= 1e-6 * mx {
        return v; // grey: no hue
    }
    let (mut hue, mut s, mut val) = rgb_to_hsv(v, mx, mn);
    let i = HUE_CENTRES.iter().rposition(|&c| c <= hue).unwrap_or(7);
    let (c0, c1) = (
        HUE_CENTRES[i],
        if i == 7 { 360.0 } else { HUE_CENTRES[i + 1] },
    );
    let t = (hue - c0) / (c1 - c0);
    let j = (i + 1) % 8;
    let mix = |k: usize| adj[i][k] * (1.0 - t) + adj[j][k] * t;
    hue = (hue + mix(0) / 100.0 * 30.0).rem_euclid(360.0);
    let sat0 = s;
    s = (s * (1.0 + mix(1) / 100.0)).clamp(0.0, 1.0);
    val *= (mix(2) / 100.0 * sat0).exp2();
    hsv_to_rgb(hue, s, val)
}

fn rgb_to_hsv(v: [f32; 3], mx: f32, mn: f32) -> (f32, f32, f32) {
    let d = mx - mn;
    let h = if mx == v[0] {
        60.0 * ((v[1] - v[2]) / d).rem_euclid(6.0)
    } else if mx == v[1] {
        60.0 * ((v[2] - v[0]) / d + 2.0)
    } else {
        60.0 * ((v[0] - v[1]) / d + 4.0)
    };
    (h, d / mx, mx)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

/// Split-tone offsets: (shadow rgb, highlight rgb, balance −1..1), or None when off.
fn split_colours(s: &[f32; 5]) -> Option<([f32; 3], [f32; 3], f32)> {
    if s[1] == 0.0 && s[3] == 0.0 {
        return None;
    }
    let tint = |hue: f32, sat: f32| {
        let c = hsv_to_rgb(hue.rem_euclid(360.0), 1.0, 1.0);
        let l = luma(&c);
        c.map(|x| (x - l) * sat / 100.0 * 0.25)
    };
    Some((tint(s[0], s[1]), tint(s[2], s[3]), s[4] / 100.0))
}

/// Local contrast: add back luminance detail (L − box blur), strongest in mid-tones.
fn clarity(px: &mut [[f32; 3]], w: usize, h: usize, amount: f32) {
    let r = (w.min(h) / 150).max(2);
    let l: Vec<f32> = px.par_iter().map(luma).collect();
    let blur = box_blur(&l, w, h, r);
    let k = amount / 100.0 * 0.6;
    px.par_iter_mut()
        .zip(l.par_iter().zip(blur.par_iter()))
        .for_each(|(c, (&l, &b))| {
            let lc = l.clamp(0.0, 1.0);
            let d = (l - b) * k * 4.0 * lc * (1.0 - lc);
            *c = c.map(|x| x + d);
        });
}

pub(crate) fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |src: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let s = &src[y * w..(y + 1) * w];
            let mut acc: f32 = (0..=r).map(|i| s[i.min(w - 1)]).sum::<f32>() + s[0] * r as f32;
            for x in 0..w {
                row[x] = acc / (2 * r + 1) as f32;
                acc += s[(x + r + 1).min(w - 1)] - s[x.saturating_sub(r)];
            }
        });
        out
    };
    let transpose = |src: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut t = vec![0f32; w * h];
        t.par_chunks_mut(h)
            .enumerate()
            .for_each(|(x, col)| (0..h).for_each(|y| col[y] = src[y * w + x]));
        t
    };
    let a = pass(src, w, h);
    let b = pass(&transpose(&a, w, h), h, w);
    transpose(&b, h, w)
}

/// Deterministic per-pixel noise in −1..1.
fn noise(seed: u64, x: u32, y: u32) -> f32 {
    let mut z = seed ^ ((x as u64) << 32 | y as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// User rotate (90° steps) → straighten (crop to the largest same-aspect rect) → crop.
pub fn apply_geometry(mut img: image::RgbImage, g: &Geometry) -> image::RgbImage {
    img = match g.rotate.unwrap_or(0) {
        90 => image::imageops::rotate90(&img),
        180 => image::imageops::rotate180(&img),
        270 => image::imageops::rotate270(&img),
        _ => img,
    };
    if let Some(a) = g.straighten.filter(|a| a.abs() > 0.01) {
        img = straighten(&img, a as f32);
    }
    if let Some([x, y, w, h]) = g.crop {
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        let (cx, cy) = ((x * iw) as u32, (y * ih) as u32);
        let (cw, ch) = (
            ((w * iw) as u32).max(1).min(img.width() - cx),
            ((h * ih) as u32).max(1).min(img.height() - cy),
        );
        img = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();
    }
    img
}

fn straighten(src: &image::RgbImage, deg: f32) -> image::RgbImage {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let (s, c) = deg.to_radians().sin_cos();
    let k = 1.0 / (c.abs() + s.abs() * w.max(h) / w.min(h));
    let (ow, oh) = ((w * k) as u32, (h * k) as u32);
    let mut out = image::RgbImage::new(ow, oh);
    let buf: &mut [u8] = &mut out;
    buf.par_chunks_mut(ow as usize * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..ow as usize {
                let (dx, dy) = (x as f32 - ow as f32 / 2.0, y as f32 - oh as f32 / 2.0);
                let (sx, sy) = (c * dx - s * dy + w / 2.0, s * dx + c * dy + h / 2.0);
                let px = bilinear(src, sx, sy);
                row[x * 3..x * 3 + 3].copy_from_slice(&px);
            }
        });
    out
}

pub(crate) fn bilinear(img: &image::RgbImage, x: f32, y: f32) -> [u8; 3] {
    let (w, h) = (img.width() as i64 - 1, img.height() as i64 - 1);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |xx: i64, yy: i64| {
        img.get_pixel(xx.clamp(0, w) as u32, yy.clamp(0, h) as u32)
            .0
    };
    let (a, b, c, d) = (
        get(x0, y0),
        get(x0 + 1, y0),
        get(x0, y0 + 1),
        get(x0 + 1, y0 + 1),
    );
    std::array::from_fn(|i| {
        let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
        let bot = c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
        (top * (1.0 - fy) + bot * fy + 0.5) as u8
    })
}

/// EV shift that moves median luminance to 0.18, clamped to ±2 EV, capped so the 99.5th
/// percentile of unclipped pixels stays ≤ 4.0 (2 EV of headroom; the sigmoid rolls it off).
/// P1 capped at 1.0, which meant a frame with bright sky could only be darkened (P3 fix).
/// Stats on a 1/16 subsample, values clamped to 1.
pub fn auto_exposure_ev(px: &[[f32; 3]]) -> f32 {
    let mut l: Vec<f32> = px
        .iter()
        .step_by(16)
        .map(|p| luma(&p.map(|c| c.clamp(0.0, 1.0))))
        .filter(|&v| v < 0.99)
        .collect();
    if l.len() < 100 {
        return 0.0; // ponytail: (almost) everything clipped, leave as shot
    }
    l.sort_unstable_by(f32::total_cmp);
    let median = l[l.len() / 2].max(1e-4);
    let p995 = l[l.len() * 995 / 1000].max(1e-4);
    let ev = (0.18 / median).log2().clamp(-2.0, 2.0);
    ev.min((4.0 / p995).log2())
}

/// y = x^c / (x^c + k): mid-grey 0.18 → target t (skew moves t), asymptote 1.
/// Applied 60% on the max channel (keeps hue) and 40% per channel (lets highlights go white).
struct Sigmoid {
    c: f32,
    k: f32,
}

impl Sigmoid {
    fn new(contrast: f32, skew: f32) -> Self {
        let c = 1.5 * (1.0 + contrast / 200.0);
        let t = (0.18 * (skew / 100.0).exp2()).clamp(0.05, 0.5);
        let m = 0.18f32.powf(c);
        Self {
            c,
            k: m * (1.0 - t) / t,
        }
    }
    fn apply(&self, x: f32) -> f32 {
        let xc = x.max(0.0).powf(self.c);
        xc / (xc + self.k)
    }
    fn apply_rgb(&self, v: [f32; 3]) -> [f32; 3] {
        let n = v[0].max(v[1]).max(v[2]);
        if n <= 1e-9 {
            return [0.0; 3];
        }
        let r = self.apply(n) / n;
        std::array::from_fn(|i| 0.6 * v[i] * r + 0.4 * self.apply(v[i]))
    }
}

fn srgb_encode(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigmoid_keeps_mid_grey_and_is_monotonic() {
        for contrast in [-100.0, 0.0, 100.0] {
            let s = Sigmoid::new(contrast, 0.0);
            assert!((s.apply(0.18) - 0.18).abs() < 1e-5);
            assert!(s.apply(0.5) < s.apply(1.0) && s.apply(1.0) < 1.0 && s.apply(0.0) == 0.0);
            let g = s.apply_rgb([0.18; 3]);
            assert!((g[0] - 0.18).abs() < 1e-5);
        }
        assert!(Sigmoid::new(0.0, 50.0).apply(0.18) > 0.18);
        assert!((srgb_encode(0.18) - 0.4614).abs() < 1e-3);
    }

    #[test]
    fn auto_exposure_targets_mid_grey() {
        let dark = vec![[0.045f32; 3]; 10_000];
        assert!((auto_exposure_ev(&dark) - 2.0).abs() < 1e-3);
        // A bright frame is no longer forced darker by the cap; only the median target applies.
        assert!(auto_exposure_ev(&vec![[0.9f32; 3]; 10_000]) < 0.0);
        let mut sky = vec![[0.02f32; 3]; 8_000];
        sky.extend(vec![[0.9f32; 3]; 2_000]);
        assert!(
            auto_exposure_ev(&sky) > 1.0,
            "dark subject + bright sky can now be lifted"
        );
        assert_eq!(auto_exposure_ev(&vec![[1.5f32; 3]; 10_000]), 0.0);
    }

    #[test]
    fn hsv_roundtrip_and_hsl_moves_only_its_hue() {
        for v in [[0.8f32, 0.3, 0.1], [0.1, 0.5, 0.9], [0.4, 0.4, 0.1]] {
            let (mx, mn) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
            let (h, s, val) = rgb_to_hsv(v, mx, mn);
            let back = hsv_to_rgb(h, s, val);
            assert!((0..3).all(|i| (back[i] - v[i]).abs() < 1e-5));
        }
        let mut adj = [[0.0; 3]; 8];
        adj[5] = [0.0, -100.0, 0.0]; // desaturate blue
        let blue = hsl([0.1, 0.1, 0.9], &adj); // hue exactly 240°
        assert!(
            (blue[0] - blue[2]).abs() < 1e-4,
            "blue fully desaturated: {blue:?}"
        );
        let red = [0.9, 0.1, 0.1];
        let r = hsl(red, &adj);
        assert!(
            (0..3).all(|i| (r[i] - red[i]).abs() < 1e-5),
            "red untouched: {r:?}"
        );
        assert_eq!(hsl([0.5; 3], &adj), [0.5; 3], "grey untouched");
    }

    #[test]
    fn grey_edge_finds_a_colour_cast() {
        use crate::look::AutoWb;
        // A blue-tinted ramp: edges are strongest in blue, so blue gain must drop.
        let px: Vec<[f32; 3]> = (0..10_000)
            .map(|i| {
                let v = 0.05 + (i % 50) as f32 * 0.01;
                [v * 0.9, v, v * 1.1]
            })
            .collect();
        let g = wb_assist(&px, AutoWb::Full).unwrap();
        assert!(g[2] < g[1] && g[0] > g[1], "{g:?}");
        assert!(wb_assist(&px, AutoWb::Off).is_none());
        let a = wb_assist(&px, AutoWb::Assist).unwrap();
        assert!((a[2] - 1.0).abs() < (g[2] - 1.0).abs(), "assist is gentler");
    }

    #[test]
    fn wb_and_box_blur_basics() {
        let g = wb_gains(100.0, 0.0);
        assert!(g[0] > 1.0 && g[2] < 1.0 && (luma(&g) - 1.0).abs() < 1e-5);
        let img = vec![1.0f32; 50 * 40];
        assert!(box_blur(&img, 50, 40, 3)
            .iter()
            .all(|&v| (v - 1.0).abs() < 1e-5));
        assert!(noise(1, 2, 3) == noise(1, 2, 3) && noise(1, 2, 3) != noise(2, 2, 3));
    }

    #[test]
    fn geometry_rotate_straighten_crop() {
        let img = image::RgbImage::new(600, 400);
        let g = Geometry {
            rotate: Some(90),
            straighten: Some(5.0),
            crop: Some([0.0, 0.0, 0.5, 0.5]),
        };
        let out = apply_geometry(img, &g);
        // rotated → 400×600; straighten shrinks by k = 1/(cos5° + sin5°·1.5) ≈ 0.88; then half.
        assert!(
            (out.width() as i32 - 176).abs() <= 2 && (out.height() as i32 - 264).abs() <= 2,
            "{:?}",
            out.dimensions()
        );
    }
}
