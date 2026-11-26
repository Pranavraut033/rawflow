// SPDX-License-Identifier: GPL-3.0-or-later
//! RAW → JPEG pipeline (P1 thin slice), see SPEC §3a:
//! rawler linear develop (demosaic, as-shot WB, cam→linear sRGB) → percentile exposure
//! normalize → preset/edit exposure → saturation → per-channel sigmoid → sRGB encode →
//! EXIF orientation → optional resize → JPEG q90.
//! ponytail: no HSL/split-tone/LUT/grain/crop yet (P2); EXIF is not copied into the JPEG yet.

use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub normalize: Normalize,
    pub adjust: Edit,
    pub attribution: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Normalize {
    pub exposure_target_ev: f32,
}

/// Slider values. Same field names in preset `adjust` and in per-photo edits.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_ev: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saturation: Option<f64>,
}

impl Edit {
    /// Set one `key=value`; Err on unknown key, bad number or out-of-range value.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let v: f64 = value
            .parse()
            .map_err(|_| format!("{key}: not a number: {value}"))?;
        let (slot, lo, hi) = match key {
            "exposure_ev" => (&mut self.exposure_ev, -3.0, 3.0),
            "contrast" => (&mut self.contrast, -100.0, 100.0),
            "saturation" => (&mut self.saturation, -100.0, 100.0),
            _ => {
                return Err(format!(
                    "unknown key {key} (P1 keys: exposure_ev, contrast, saturation)"
                ))
            }
        };
        if !(lo..=hi).contains(&v) {
            return Err(format!("{key}={v} out of range {lo}..{hi}"));
        }
        *slot = Some(v);
        Ok(())
    }

    /// Canonical JSON, so equal edits hash equally.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("edit serializes")
    }
}

pub fn bundled_preset() -> Preset {
    serde_json::from_str(include_str!("../../../presets/true-natural.json"))
        .expect("bundled preset is valid")
}

impl Preset {
    /// Key stored in the index (`id@version`), part of the edit hash.
    pub fn key(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

#[derive(Debug, Serialize)]
pub struct RenderInfo {
    pub width: u32,
    pub height: u32,
    pub auto_ev: f32,
    pub total_ev: f32,
    pub orientation: u16,
}

/// Render one ARW to a JPEG at `out` (written to `out.tmp` then renamed).
pub fn render(
    arw: &Path,
    preset: &Preset,
    edit: &Edit,
    out: &Path,
    max_size: Option<u32>,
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

    let auto_ev = auto_exposure_ev(&img.data) + preset.normalize.exposure_target_ev;
    let total_ev = auto_ev
        + preset.adjust.exposure_ev.unwrap_or(0.0) as f32
        + edit.exposure_ev.unwrap_or(0.0) as f32;
    let gain = total_ev.exp2();
    let sat = 1.0
        + (preset.adjust.saturation.unwrap_or(0.0) as f32 + edit.saturation.unwrap_or(0.0) as f32)
            / 100.0;
    let contrast =
        preset.adjust.contrast.unwrap_or(0.0) as f32 + edit.contrast.unwrap_or(0.0) as f32;
    let curve = Sigmoid::new(contrast);

    let (w, h) = (img.dim().w as u32, img.dim().h as u32);
    let mut rgb8 = vec![0u8; img.data.len() * 3];
    img.data
        .par_iter_mut()
        .zip(rgb8.par_chunks_mut(3))
        .for_each(|(p, o)| {
            let px = desaturate_highlights(p.map(|c| c.max(0.0))).map(|c| c * gain);
            let l = luma(&px);
            for i in 0..3 {
                o[i] = to_u8(srgb_encode(curve.apply((l + (px[i] - l) * sat).max(0.0))));
            }
        });
    drop(img);

    let mut out_img = image::RgbImage::from_raw(w, h, rgb8).ok_or("buffer size")?;
    out_img = match orientation {
        3 => image::imageops::rotate180(&out_img),
        6 => image::imageops::rotate90(&out_img),
        8 => image::imageops::rotate270(&out_img),
        _ => out_img,
    };
    if let Some(m) = max_size {
        if out_img.width().max(out_img.height()) > m {
            let d = image::DynamicImage::ImageRgb8(out_img).resize(
                m,
                m,
                image::imageops::FilterType::Triangle,
            );
            out_img = d.into_rgb8();
        }
    }
    let (ow, oh) = out_img.dimensions();
    let tmp = out.with_extension("jpg.tmp");
    jpeg_encoder::Encoder::new_file(&tmp, 90)?.encode(
        &out_img,
        ow as u16,
        oh as u16,
        jpeg_encoder::ColorType::Rgb,
    )?;
    std::fs::rename(&tmp, out)?;
    Ok(RenderInfo {
        width: ow,
        height: oh,
        auto_ev,
        total_ev,
        orientation,
    })
}

/// Blown areas keep the WB tint of the unclipped channels (pink/magenta skies). Fade pixels
/// whose brightest channel is near sensor clip toward neutral grey.
/// ponytail: crude; a real highlight-reconstruction module is P2.
fn desaturate_highlights(p: [f32; 3]) -> [f32; 3] {
    let m = p[0].max(p[1]).max(p[2]);
    let t = ((m - 0.75) / 0.25).clamp(0.0, 1.0);
    if t == 0.0 {
        return p;
    }
    let t = t * t * (3.0 - 2.0 * t); // smoothstep
    let l = luma(&p).max(m * 0.9); // lift toward the bright end, not toward a darker grey
    p.map(|c| c + (l - c) * t)
}

fn luma(p: &[f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// EV shift that moves median luminance to 0.18, clamped to ±2 EV, capped so the 99.5th
/// percentile of unclipped pixels stays ≤ 1.0. Stats on a 1/16 subsample, values clamped to 1.
fn auto_exposure_ev(px: &[[f32; 3]]) -> f32 {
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
    ev.min((1.0 / p995).log2())
}

/// y = x^c / (x^c + k): mid-grey 0.18 stays 0.18, contrast steepens around it, asymptote 1.
struct Sigmoid {
    c: f32,
    k: f32,
}

impl Sigmoid {
    fn new(contrast: f32) -> Self {
        let c = 1.5 * (1.0 + contrast / 200.0);
        let m = 0.18f32.powf(c);
        Self {
            c,
            k: m * (1.0 - 0.18) / 0.18,
        }
    }
    fn apply(&self, x: f32) -> f32 {
        let xc = x.powf(self.c);
        xc / (xc + self.k)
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
            let s = Sigmoid::new(contrast);
            assert!((s.apply(0.18) - 0.18).abs() < 1e-5);
            assert!(s.apply(0.5) < s.apply(1.0) && s.apply(1.0) < 1.0 && s.apply(0.0) == 0.0);
        }
        assert!((srgb_encode(0.18) - 0.4614).abs() < 1e-3);
    }

    #[test]
    fn edit_validation_and_canonical_json() {
        let mut e = Edit::default();
        e.set("exposure_ev", "0.30").unwrap();
        let mut f = Edit::default();
        f.set("exposure_ev", "0.3").unwrap();
        assert_eq!(e.to_json(), f.to_json());
        assert!(e.set("exposure_ev", "9").is_err());
        assert!(e.set("vibrance", "1").is_err());
        assert!(e.set("contrast", "abc").is_err());
        assert_eq!(Edit::default().to_json(), "{}");
    }

    #[test]
    fn auto_exposure_targets_mid_grey() {
        let dark = vec![[0.045f32; 3]; 10_000]; // 2 EV under 0.18
        assert!((auto_exposure_ev(&dark) - 2.0).abs() < 1e-3);
        let bright = vec![[0.9f32; 3]; 10_000];
        assert!(auto_exposure_ev(&bright) < 0.0);
        assert_eq!(auto_exposure_ev(&vec![[1.5f32; 3]; 10_000]), 0.0);
        bundled_preset();
    }
}
