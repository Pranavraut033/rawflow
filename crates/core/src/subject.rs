// SPDX-License-Identifier: GPL-3.0-or-later
//! Automatic subject lift: find people with a segmentation model, brighten only them.
//!
//! Model: U-2-Net human segmentation (`u2net_human_seg.onnx`, Xuebin Qin et al., Apache-2.0),
//! the copy hosted in rembg's release assets. Opt-in download like the scene model.
//! Chosen over the 4.6 MB `u2netp` after a side-by-side on the owner's 14 rejected photos:
//! u2netp often picked clouds or bridges, human_seg found the people (docs/p3-subject.md).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::PathBuf;

pub const MODEL_ID: &str = "u2net-human-seg";
pub const MODEL_FILE: &str = "u2net_human_seg.onnx";
pub const MODEL_URL: &str =
    "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2net_human_seg.onnx";
pub const MODEL_BYTES: u64 = 175_997_641;
pub const MODEL_BLAKE3: &str = "71a0354b1cfafe7241c9d46b08cea3af8904818f8ac4c649317e24945f4bbb83";
pub const MODEL_LICENSE: &str =
    "Apache-2.0 (U-2-Net by Xuebin Qin et al.; file from the rembg project's releases)";
pub const SIZE: usize = 320;
pub const MAX_LIFT_EV: f32 = 0.6;
/// Grid of the edge-refined mask the render uses (≈9 px per cell on a 6000 px frame).
pub const REFINED: usize = 640;

/// Guided filter (He, Sun & Tang 2010): smooths mask `p` while snapping its edges to edges
/// of the guide `i` (n² grids, i in 0..1). The lift then stops at the subject's outline: the
/// whole person gets one gain (their contrast survives) and the sky next to them gets none.
pub fn guided(p: &[f32], i: &[f32], n: usize, r: usize, eps: f32) -> Vec<f32> {
    let b = |v: &[f32]| crate::render::box_blur(v, n, n, r);
    let ii: Vec<f32> = i.iter().map(|x| x * x).collect();
    let ip: Vec<f32> = i.iter().zip(p).map(|(a, b)| a * b).collect();
    let (mi, mp, mii, mip) = (b(i), b(p), b(&ii), b(&ip));
    let a: Vec<f32> = mii
        .iter()
        .zip(&mi)
        .zip(mip.iter().zip(&mp))
        .map(|((&mii, &mi), (&mip, &mp))| {
            let var = mii - mi * mi;
            (mip - mi * mp) / (var + eps)
        })
        .collect();
    let bb: Vec<f32> = mp
        .iter()
        .zip(&a)
        .zip(&mi)
        .map(|((&mp, &a), &mi)| mp - a * mi)
        .collect();
    let (ma, mb) = (b(&a), b(&bb));
    ma.iter()
        .zip(&mb)
        .zip(i)
        .map(|((&ma, &mb), &i)| (ma * i + mb).clamp(0.0, 1.0))
        .collect()
}

/// Feather radius on an `n × n` grid proportional to the subject's linear size.
pub fn feather_radius(mask: &[f32], n: usize) -> usize {
    let count = mask.iter().filter(|&&m| m > 0.5).count();
    if count == 0 {
        return 0;
    }
    let side = (count as f32).sqrt();
    ((side * 0.015).round() as usize).clamp(1, (n / 32).max(1))
}

/// Guided filter, feathered by subject size.
fn snapped(p: &[f32], i: &[f32], n: usize) -> Vec<f32> {
    let q = guided(p, i, n, 8, 1e-3);
    match feather_radius(p, n) {
        0 => q,
        r => crate::render::box_blur(&q, n, n, r),
    }
}

/// The lift's mask: `snapped`, then fade out where the guide is far
/// brighter than the subject's own median (sky right behind a backlit person, which the filter
/// alone leaves ~40% lifted). Relative to the subject, so its highlights keep the full lift.
pub fn refine(p: &[f32], i: &[f32], n: usize) -> Vec<f32> {
    let q = snapped(p, i, n);
    let mut inside: Vec<f32> = i
        .iter()
        .zip(p)
        .filter(|(_, m)| **m > 0.5)
        .map(|(v, _)| *v)
        .collect();
    if inside.is_empty() {
        return q;
    }
    inside.sort_unstable_by(f32::total_cmp);
    let Some(&mid) = inside.get(inside.len() / 2) else {
        return q;
    };
    let med = mid.max(0.02); // sqrt-luminance
    q.iter()
        .zip(i)
        .map(|(m, v)| {
            let t = ((v / med - 1.8) / (2.8 - 1.8)).clamp(0.0, 1.0);
            (m * (1.0 - t * t * (3.0 - 2.0 * t))).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn model_path() -> PathBuf {
    crate::shoot::data_dir()
        .join("models")
        .join(MODEL_ID)
        .join(MODEL_FILE)
}

pub fn model_present() -> bool {
    std::fs::metadata(model_path()).is_ok_and(|m| m.len() == MODEL_BYTES)
}

/// Whether subject light can run: the `clip` feature is compiled in and the model file is present.
pub fn available() -> bool {
    cfg!(feature = "clip") && model_present()
}

/// U-2-Net preprocessing (as rembg): resize to 320², divide by the image max, ImageNet mean/std.
// proven: r is SIZE × SIZE, so i < SIZE² and c < 3; out holds 3 * SIZE² values. Per-image loop.
#[allow(clippy::indexing_slicing)]
pub fn preprocess(img: &image::RgbImage) -> Vec<f32> {
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    let r = image::imageops::resize(
        img,
        SIZE as u32,
        SIZE as u32,
        image::imageops::FilterType::Triangle,
    );
    let mx = r.as_raw().iter().copied().max().unwrap_or(255).max(1) as f32;
    let mut out = vec![0f32; 3 * SIZE * SIZE];
    for (i, p) in r.pixels().enumerate() {
        for c in 0..3 {
            out[c * SIZE * SIZE + i] = (p[c] as f32 / mx - MEAN[c]) / STD[c];
        }
    }
    out
}

/// What the mask says about the subject, measured on linear luminance.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct SubjectStats {
    /// Fraction of the frame that is subject (mask > 0.5).
    pub coverage: f32,
    pub subject_median: f32,
    pub frame_median: f32,
}

/// `mask` (SIZE², 0..1) against linear luminance sampled on the same SIZE² grid.
pub fn stats(mask: &[f32], lum: &[f32]) -> Option<SubjectStats> {
    let mut subj: Vec<f32> = mask
        .iter()
        .zip(lum)
        .filter(|(m, _)| **m > 0.5)
        .map(|(_, l)| *l)
        .collect();
    let mut all: Vec<f32> = lum.to_vec();
    if subj.len() < 50 {
        return None;
    }
    subj.sort_unstable_by(f32::total_cmp);
    all.sort_unstable_by(f32::total_cmp);
    Some(SubjectStats {
        coverage: subj.len() as f32 / mask.len() as f32,
        subject_median: (*subj.get(subj.len() / 2)?).max(1e-5),
        frame_median: (*all.get(all.len() / 2)?).max(1e-5),
    })
}

/// EV to add to the subject: bring its median toward mid-grey, only when it is clearly darker
/// than the frame and the subject is a plausible size. 0 = no lift.
pub fn lift_ev(s: &SubjectStats) -> f32 {
    let darker_by = (s.frame_median / s.subject_median).log2();
    if !(0.01..=0.7).contains(&s.coverage) || darker_by < 0.7 {
        return 0.0;
    }
    // Aim 0.8 stop under mid-grey, cap 0.6 EV. +2 EV looked pasted on (DSC01434); in the P4
    // review every photo still flagged "flat" sat at the old 1 EV cap (DSC01520, DSC01658).
    ((0.18 / s.subject_median).log2() - 0.8).clamp(0.0, MAX_LIFT_EV)
}

/// Soften the 320² mask so the lift blends into its surroundings (box blur, 2 passes).
// proven: mask is SIZE² (SubjectModel::mask checks its length), so every index a * n + d and
// b * n + a stays below n² = SIZE².
#[allow(clippy::indexing_slicing)]
pub fn feather(mask: &[f32]) -> Vec<f32> {
    let n = SIZE;
    let r = 6usize; // ≈2% of the frame per pass; softer edges hide the mask
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0f32; n * n];
        for a in 0..n {
            for b in 0..n {
                let (mut s, mut k) = (0f32, 0f32);
                for d in b.saturating_sub(r)..=(b + r).min(n - 1) {
                    s += if horizontal {
                        src[a * n + d]
                    } else {
                        src[d * n + a]
                    };
                    k += 1.0;
                }
                if horizontal {
                    out[a * n + b] = s / k
                } else {
                    out[b * n + a] = s / k
                }
            }
        }
        out
    };
    let m = pass(&pass(mask, true), false);
    pass(&pass(&m, true), false)
}

/// Bilinear sample of a square n² mask (n = √len: SIZE² from the model, REFINED² after the
/// guided filter) at normalised coordinates (u, v) in 0..1.
// proven: mask is a square grid (callers pass SIZE² or REFINED²), so side * side == mask.len() and
// x0, x1, y0, y1 are all below side. Hot per-pixel path: no allocation, same arithmetic.
#[allow(clippy::indexing_slicing)]
pub fn sample(mask: &[f32], u: f32, v: f32) -> f32 {
    let side = (mask.len() as f64).sqrt().round() as usize;
    let n = side as f32 - 1.0;
    let (x, y) = ((u * n).clamp(0.0, n), (v * n).clamp(0.0, n));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(side - 1), (y0 + 1).min(side - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |xx: usize, yy: usize| mask[yy * side + xx];
    (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy)
        + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy
}

/// The lowest `raw_max` that counts as a person for a mask (S02 §3.3b): the model's own middle value.
/// Measured on 37 photos (docs/spikes.md, Masks): people 0.98 and up, most photos without any under 0.25.
pub const FOUND_MIN: f32 = 0.5;

/// What the model says of one photo, before any use of it (S02 §3.3b). Both grids are REFINED².
pub struct People {
    /// The model's mask, stretched to 0..1.
    pub px: Vec<f32>,
    /// The photo's perceptual luminance, which the mask's edges are snapped to.
    pub guide: Vec<f32>,
    /// `Mask::raw_max`.
    pub raw_max: f32,
}

impl People {
    /// The weights of a people mask; `None` = no person found, where `px` is only stretched noise.
    pub fn weights(&self) -> Option<Vec<f32>> {
        // Without the lift's fade in bright places, which would leave a hole in a white scarf.
        (self.raw_max >= FOUND_MIN).then(|| snapped(&self.px, &self.guide, REFINED))
    }
}

/// Runs the model on the decode `px` as shot at `seen_ev`, the measured auto exposure as shot (0 for a non-RAW): what
/// it finds depends on the photo alone. `None` = the model is not here, or failed.
#[cfg(feature = "clip")]
pub fn find(px: &[[f32; 3]], w: usize, h: usize, seen_ev: f32) -> Option<People> {
    use crate::render::{luma, srgb_encode, to_u8};
    if !model_present() {
        return None;
    }
    let gain = seen_ev.exp2();
    let small = image::RgbImage::from_fn(SIZE as u32, SIZE as u32, |x, y| {
        let at = (y as usize * h / SIZE) * w + x as usize * w / SIZE;
        let c = px
            .get(at)
            .copied()
            .unwrap_or_default()
            .map(|v| (v * gain).max(0.0));
        image::Rgb(c.map(|v| to_u8(srgb_encode(v.min(1.0)))))
    });
    // Borrowed from the shared pool: loading it per photo made a 259-photo run take 25 min, and
    // one per worker thread held a 200–300 MB session per thread.
    let mask = crate::mem::SUBJECT
        .get(SubjectModel::load)
        .ok()?
        .mask(&small)
        .ok()?;
    // For the edge-aware refinement on a finer grid, guided by the image's own (perceptual) luminance.
    let n = REFINED;
    let guide: Vec<f32> = (0..n * n)
        .map(|k| {
            let (x, y) = ((k % n) * w / n, (k / n) * h / n);
            let p = px.get(y * w + x).copied().unwrap_or_default();
            (luma(&p.map(|c| c.max(0.0))) * gain).clamp(0.0, 1.0).sqrt()
        })
        .collect();
    let up: Vec<f32> = (0..n * n)
        .map(|k| {
            let (u, v) = (
                (k % n) as f32 / (n - 1) as f32,
                (k / n) as f32 / (n - 1) as f32,
            );
            sample(&mask.px, u, v)
        })
        .collect();
    Some(People {
        px: up,
        guide,
        raw_max: mask.raw_max,
    })
}

#[cfg(not(feature = "clip"))]
pub fn find(_: &[[f32; 3]], _: usize, _: usize, _: f32) -> Option<People> {
    None
}

/// What the model found.
#[cfg(feature = "clip")]
pub struct Mask {
    /// SIZE × SIZE, stretched so that its lowest value is 0 and its highest 1; all 0 when the model gave 0.
    pub px: Vec<f32>,
    /// The model's highest value before the stretch, 0..1: how sure it is that a person is in the picture. Near 0
    /// there is none, and `px` is then only stretched noise.
    pub raw_max: f32,
}

#[cfg(feature = "clip")]
pub struct SubjectModel {
    session: ort::session::Session,
}

#[cfg(feature = "clip")]
impl SubjectModel {
    pub fn load() -> Result<Self, String> {
        if !model_present() {
            return Err(format!(
                "subject model not downloaded; run `rawflow models fetch subject` ({} MB)",
                MODEL_BYTES / 1_000_000
            ));
        }
        // CoreML (ort's macOS default) compiles this model for about 14 s in every process that loads it.
        let session = ort::session::Session::builder(crate::scene::ort_env()?)
            .map_err(|e| format!("loading subject model: {e}"))?
            .with_auto_device(ort::session::builder::AutoDevicePolicy::PreferCPU)
            .map_err(|e| format!("loading subject model: {e}"))?
            .commit_from_file(model_path())
            .map_err(|e| format!("loading subject model: {e}"))?;
        Ok(Self { session })
    }

    /// The people in `img`.
    // proven: out[0] is the fused mask of the pinned U-2-Net (its BLAKE3 is checked at fetch);
    // the length check below makes the SIZE² contract that feather and sample rely on hold.
    #[allow(clippy::indexing_slicing)]
    pub fn mask(&mut self, img: &image::RgbImage) -> Result<Mask, String> {
        let input = ort::value::Tensor::from_array(([1usize, 3, SIZE, SIZE], preprocess(img)))
            .map_err(|e| e.to_string())?;
        let out = self
            .session
            .run(ort::inputs!["input.1" => input])
            .map_err(|e| e.to_string())?;
        let (_, m) = out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        if m.len() != SIZE * SIZE {
            return Err(format!(
                "subject model gave {} mask values, expected {}",
                m.len(),
                SIZE * SIZE
            ));
        }
        let (lo, hi) = m
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        Ok(Mask {
            px: m.iter().map(|x| (x - lo) / (hi - lo).max(1e-8)).collect(),
            raw_max: hi,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn lifts_only_a_dark_subject_of_plausible_size() {
        // Half the 320² grid is a dark subject (0.02), the rest a bright sky (0.6).
        let n = SIZE * SIZE;
        let mask: Vec<f32> = (0..n).map(|i| if i < n / 4 { 1.0 } else { 0.0 }).collect();
        let lum: Vec<f32> = (0..n).map(|i| if i < n / 4 { 0.02 } else { 0.6 }).collect();
        let s = stats(&mask, &lum).unwrap();
        let ev = lift_ev(&s);
        assert_eq!(ev, MAX_LIFT_EV, "very dark subject gets the capped lift");
        // Subject already as bright as the frame → no lift.
        let even = vec![0.3f32; n];
        assert_eq!(lift_ev(&stats(&mask, &even).unwrap()), 0.0);
        // Mask covering everything → not a subject.
        assert_eq!(lift_ev(&stats(&vec![1.0; n], &lum).unwrap()), 0.0);
        assert!(stats(&vec![0.0; n], &lum).is_none());
    }

    #[test]
    fn guided_filter_snaps_to_the_guide_edge() {
        // Guide: dark left half (subject), bright right half (sky). Mask from the coarser model
        // grid: spills 3 cells past the edge. After filtering, the sky side is ~0.
        let n = 64;
        let guide: Vec<f32> = (0..n * n)
            .map(|k| if k % n < 32 { 0.1 } else { 0.8 })
            .collect();
        let mask: Vec<f32> = (0..n * n)
            .map(|k| if k % n < 35 { 1.0 } else { 0.0 })
            .collect();
        let q = refine(&mask, &guide, n);
        let row = 32 * n;
        assert!(q[row + 20] > 0.9, "subject keeps the lift: {}", q[row + 20]);
        // A subject highlight at 1.5× the subject median keeps the full lift.
        let mut g2 = guide.clone();
        g2[row + 20] = 0.15;
        assert!(refine(&mask, &g2, n)[row + 20] > 0.85);
        assert!(
            q[row + 33] < 0.15,
            "sky next to it doesn't: {}",
            q[row + 33]
        );
        assert_eq!(mask[row + 33], 1.0, "the input did spill there");
    }

    #[test]
    fn feather_and_sample_stay_in_range() {
        let n = SIZE * SIZE;
        let mask: Vec<f32> = (0..n)
            .map(|i| if (i % SIZE) < SIZE / 2 { 1.0 } else { 0.0 })
            .collect();
        let f = feather(&mask);
        assert!(f.iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(sample(&f, 0.1, 0.5) > 0.9 && sample(&f, 0.9, 0.5) < 0.1);
        let mid = sample(&f, 0.5, 0.5);
        assert!(mid > 0.2 && mid < 0.8, "edge is soft: {mid}");
    }

    #[test]
    fn refine_keeps_range_and_softens_hard_edge() {
        let n = 64;
        // Hard binary mask with moderate guide contrast (not sky-bright, so fade-out stays off).
        let guide: Vec<f32> = (0..n * n)
            .map(|k| if k % n < 32 { 0.25 } else { 0.35 })
            .collect();
        let mask: Vec<f32> = (0..n * n)
            .map(|k| if k % n < 32 { 1.0 } else { 0.0 })
            .collect();
        let q = refine(&mask, &guide, n);
        assert!(q.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        let row = 32 * n;
        assert!(q[row + 10] > 0.9, "inside stays strong: {}", q[row + 10]);
        assert!(q[row + 54] < 0.1, "outside stays weak: {}", q[row + 54]);
        // Hard step (1.0 -> 0.0 across 31..32) becomes a soft transition with intermediate values.
        let edge_step = (q[row + 31] - q[row + 32]).abs();
        assert!(
            edge_step < 0.85,
            "hard edge should be softened: left={}, right={}",
            q[row + 31],
            q[row + 32]
        );
        assert!(
            (30..=33).any(|x| q[row + x] > 0.05 && q[row + x] < 0.95),
            "transition band has intermediate values"
        );
        // Feather radius grows with subject size on the refined grid.
        let small: Vec<f32> = (0..REFINED * REFINED)
            .map(|k| {
                if k % REFINED < 64 && k / REFINED < 64 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let large: Vec<f32> = (0..REFINED * REFINED)
            .map(|k| {
                if k % REFINED < 400 && k / REFINED < 400 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        assert!(feather_radius(&large, REFINED) > feather_radius(&small, REFINED));
    }
}
