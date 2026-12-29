// SPDX-License-Identifier: GPL-3.0-or-later
//! RAW → JPEG pipeline, SPEC §3a order:
//! rawler linear develop (demosaic), blown channels rebuilt, as-shot WB, cam→linear sRGB (signed)
//! → retouch spots (`retouch.rs`), only when the photo has any
//! → **scene-linear**: highlight fade (only RAWs without a D65 matrix), noise reduction,
//!   `wb_preset` (back to camera RGB and through the matrix again, `CamWb`), dehaze, exposure (auto + preset + edit),
//!   WB shift, contrast of the masks (`local.rs`; their other sliders add to the photo's), tone regions, saturation/vibrance, HSL, monochrome
//! → sigmoid tone curve (contrast, skew, partial hue preservation) → sRGB encode
//! → **display**: clarity, `.cube` LUT × strength, split tone, fade, vignette, grain
//! → lens distortion (camera's knots, manual amount) → orientation, rotate, straighten, crop, resize
//! → JPEG q90 (+ EXIF).
//! Slider maths are our own simple formulas (not ported from darktable or RapidRAW).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::look::{Geometry, Params};
use crate::lut::Lut;
use crate::preset::Preset;
use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use rayon::prelude::*;
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// Pipeline errors with the stable codes of S02 §4. `Display` is the sentence the user sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    DecodeUnsupported,
    DecodeCorrupt,
    /// The preset ref whose LUT file is absent.
    LutMissing(String),
    /// The cause, as text.
    Io(String),
    Encode,
    /// The grey-point picker found a channel mean below 1e-4 or above 0.98.
    PickUnusable,
}

impl RenderError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::DecodeUnsupported => "E_DECODE_UNSUPPORTED",
            Self::DecodeCorrupt => "E_DECODE_CORRUPT",
            Self::LutMissing(_) => "E_LUT_MISSING",
            Self::Io(_) => "E_RENDER_IO",
            Self::Encode => "E_RENDER_ENCODE",
            Self::PickUnusable => "E_PICK_UNUSABLE",
        }
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DecodeUnsupported => {
                write!(f, "rawflow cannot open this kind of file or camera yet.")
            }
            Self::DecodeCorrupt => write!(
                f,
                "This file is damaged or incomplete and could not be read."
            ),
            Self::LutMissing(r) => write!(
                f,
                "The look file of preset {r} is missing. Reinstall the preset."
            ),
            Self::Io(cause) => write!(f, "The file could not be read or written: {cause}."),
            Self::Encode => write!(f, "The photo could not be saved as JPEG."),
            Self::PickUnusable => write!(
                f,
                "That spot is too dark or too bright. Pick a grey area that is not clipped."
            ),
        }
    }
}

impl std::error::Error for RenderError {}

/// White-balance preset of the decode (S01 §3.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
// `edit::WbPreset` holds the same name; one schema name per type keeps both stable (S14 §2.10).
#[cfg_attr(feature = "schema", schemars(rename = "RenderWbPreset"))]
#[serde(rename_all = "snake_case")]
pub enum WbPreset {
    #[default]
    AsShot,
    Daylight,
    Cloudy,
    Shade,
    Tungsten,
    Fluorescent,
    Flash,
}

/// Stage 1 output (S02 §3.10): linear sRGB primaries, f32, decoded orientation.
#[derive(Debug, Clone)]
pub struct Linear {
    pub px: Vec<[f32; 3]>,
    pub w: usize,
    pub h: usize,
    pub orientation: u16,
    pub raw: bool,
    pub knots: Option<Vec<f32>>,
    /// The camera's colour, for a RAW with a 3×3 D65 matrix: `wb_preset` works, its highlights were rebuilt in camera
    /// space at decode, and `px` keeps its negative (out of gamut) values, which the way back to camera RGB needs.
    pub cam: Option<CamColor>,
}

/// What stage 1 turned camera RGB into linear sRGB with (S02 §3.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CamColor {
    /// XYZ → camera for D65.
    pub xyz2cam: [[f32; 3]; 3],
    /// The as-shot coefficients.
    pub wb: [f32; 3],
    /// The value the sensor stops at in each channel: 1.0 (the white level) or more, or below 0.98 for a body that
    /// saturates under its listed white level ([`clip_levels`]).
    pub top: [f32; 3],
}

impl Linear {
    /// Whether stage 2 fades bright pixels to neutral (S02 §3.3): only a RAW that rawler calibrated. Where the
    /// highlights were rebuilt at decode, blown pixels are neutral already and a fade would undo the rest.
    pub fn fades(&self) -> bool {
        self.raw && self.cam.is_none()
    }
}

/// Display-encoded float frame (S02 §3.10), not clamped.
#[derive(Debug, Clone)]
pub struct Frame32 {
    pub px: Vec<[f32; 3]>,
    pub w: usize,
    pub h: usize,
}

/// Panic guard (S02 §3.2): a panic inside `f` becomes `E_DECODE_UNSUPPORTED`.
pub fn guard<T>(f: impl FnOnce() -> Result<T, RenderError>) -> Result<T, RenderError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or(Err(RenderError::DecodeUnsupported))
}

fn io_err(e: std::io::Error) -> RenderError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        RenderError::DecodeCorrupt
    } else {
        RenderError::Io(e.to_string())
    }
}

/// The code of a rawler error (S02 §3.2).
pub fn raw_err(e: rawler::RawlerError) -> RenderError {
    match e {
        rawler::RawlerError::Unsupported { .. } => RenderError::DecodeUnsupported,
        // rawler has no code of its own for this: Nikon's High Efficiency files end here, and they are whole.
        rawler::RawlerError::DecoderFailed(m) if m.contains("not supported") => {
            RenderError::DecodeUnsupported
        }
        rawler::RawlerError::DecoderFailed(_) => RenderError::DecodeCorrupt,
    }
}

fn img_err(e: image::ImageError) -> RenderError {
    match e {
        image::ImageError::Unsupported(_) => RenderError::DecodeUnsupported,
        image::ImageError::IoError(e) => io_err(e),
        _ => RenderError::DecodeCorrupt,
    }
}

/// Stage 1 (S02 §3.2): RAW through rawler at the as-shot white balance, JPEG/PNG/TIFF through `image`.
pub fn decode(path: &Path) -> Result<Linear, RenderError> {
    if is_raster(path) {
        guard(|| decode_image(path))
    } else {
        guard(|| decode_raw(path))
    }
}

/// Pixels `decode(path)` will hold, read without decoding, for budgeting before a decode: a
/// raster's header size, a RAW's sensor size (at least the decoded size, which is cropped).
/// `None` when the file cannot be read that way, and for DNG: rawler 0.8 decodes a DNG's pixels
/// even for a `dummy` image (`plain_image_from_ifd`), so its size is not read here at all.
pub fn decoded_px(path: &Path) -> Option<u64> {
    guard(|| {
        let (w, h) = if is_raster(path) {
            let (w, h) = image::ImageReader::open(path)
                .map_err(io_err)?
                .with_guessed_format()
                .map_err(io_err)?
                .into_dimensions()
                .map_err(img_err)?;
            (w as usize, h as usize)
        } else {
            let src = RawSource::new(path).map_err(io_err)?;
            let dec = rawler::get_decoder(&src).map_err(raw_err)?;
            if dec.format_hint() == rawler::decoders::FormatHint::DNG {
                return Err(RenderError::DecodeUnsupported);
            }
            // `dummy`: ARW's decompressors return an unfilled buffer before decompressing
            // (read in rawler 0.8); the other formats were not checked one by one.
            let raw = dec
                .raw_image(&src, &RawDecodeParams::default(), true)
                .map_err(raw_err)?;
            (raw.width, raw.height)
        };
        Ok((w as u64).saturating_mul(h as u64))
    })
    .ok()
}

/// Colour temperature of a `wb_preset` (S02 §3.5); `None` for as shot.
fn wb_kelvin(wb: WbPreset) -> Option<f32> {
    match wb {
        WbPreset::AsShot => None,
        WbPreset::Daylight => Some(5500.0),
        WbPreset::Cloudy => Some(6500.0),
        WbPreset::Shade => Some(7500.0),
        WbPreset::Tungsten => Some(2850.0),
        WbPreset::Fluorescent => Some(3800.0),
        WbPreset::Flash => Some(6000.0),
    }
}

/// Planckian locus `(x, y)` for a colour temperature, Kim et al. cubic approximation (S02 §3.5, D4:
/// the 1667–4000 K x term is `−0.2343580e6/T²`). Worked in f64, returned as f32.
pub fn cct_to_xy(kelvin: f32) -> (f32, f32) {
    let t = f64::from(kelvin);
    let x = if t <= 4000.0 {
        -0.266_123_9e9 / (t * t * t) - 0.234_358_0e6 / (t * t) + 0.877_695_6e3 / t + 0.179_910
    } else {
        -3.025_846_9e9 / (t * t * t) + 2.107_037_9e6 / (t * t) + 0.222_634_7e3 / t + 0.240_390
    };
    let y = if t <= 2222.0 {
        -1.106_381_4 * x * x * x - 1.348_110_20 * x * x + 2.185_558_32 * x - 0.202_196_83
    } else if t <= 4000.0 {
        -0.954_947_6 * x * x * x - 1.374_185_93 * x * x + 2.091_370_15 * x - 0.167_488_67
    } else {
        3.081_758_0 * x * x * x - 5.873_386_70 * x * x + 3.751_129_97 * x - 0.370_014_83
    };
    (x as f32, y as f32)
}

/// Camera-space white-balance coefficients `[r, g, b, g]` for `kelvin` (S02 §3.5); `None` when
/// there is no matrix or the result is not usable.
pub fn wb_preset_coeffs(matrix: Option<&[[f32; 3]; 3]>, kelvin: f32) -> Option<[f32; 4]> {
    let m = matrix?;
    let (x, y) = cct_to_xy(kelvin);
    let [r, g, b] = rawler::imgop::xyz::xy_whitepoint_to_wb_coeff(x, y, m);
    let ok = [r, g, b].iter().all(|c| c.is_finite() && *c > 0.0);
    // Divided by its own G: the G entries are exactly 1.
    ok.then(|| [r / g, 1.0, b / g, 1.0])
}

/// The 3×3 XYZ→camera matrix of a RAW (S02 §3.5): the D65 one; `None` when rawler has none for D65 or
/// the sensor has four colours (its matrix is 4×3).
fn camera_matrix(raw: &rawler::RawImage) -> Option<[[f32; 3]; 3]> {
    use rawler::imgop::xyz::Illuminant;
    let found = raw.color_matrix_find_first([Illuminant::D65]);
    match found?.1.as_slice() {
        [a, b, c, d, e, f, g, h, i] => Some([[*a, *b, *c], [*d, *e, *f], [*g, *h, *i]]),
        _ => None,
    }
}

/// JPEG, PNG or TIFF by extension (decoded by `image`); anything else goes to rawler.
pub(crate) fn is_raster(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        ext.as_deref(),
        Some("jpg" | "jpeg" | "png" | "tif" | "tiff")
    )
}

fn decode_raw(path: &Path) -> Result<Linear, RenderError> {
    let src = RawSource::new(path).map_err(io_err)?;
    let dec = rawler::get_decoder(&src).map_err(raw_err)?;
    let params = RawDecodeParams::default();
    let raw = dec.raw_image(&src, &params, false).map_err(raw_err)?;
    // rawler's RawImage.orientation is not set for Sony; EXIF is (spikes.md S1).
    let orientation = dec
        .raw_metadata(&src, &params)
        .map_err(raw_err)?
        .exif
        .orientation
        .unwrap_or(1);
    Ok(Linear {
        orientation,
        knots: crate::lens::knots_for(src.buf()),
        ..linear_from_raw(&raw)?
    })
}

/// Stage 1 of a RAW from its sensor data (S02 §3.2), with orientation 1 and no lens knots.
#[doc(hidden)]
pub fn linear_from_raw(raw: &rawler::RawImage) -> Result<Linear, RenderError> {
    let matrix = camera_matrix(raw);
    let mut steps = vec![
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::CropActiveArea,
        ProcessingStep::CropDefault,
    ];
    if matrix.is_none() {
        // rawler's own calibration also handles four colours and other illuminants.
        steps.extend([ProcessingStep::WhiteBalance, ProcessingStep::Calibrate]);
    }
    let developed = RawDevelop::new_with(&steps).develop_intermediate(raw);
    let Intermediate::ThreeColor(mut img) = developed.map_err(raw_err)? else {
        return Err(RenderError::DecodeUnsupported);
    };
    let cam = matrix.map(|xyz2cam| {
        let [r, g, b, _] = raw.wb_coeffs;
        // Old files may hold no coefficients, and a damaged one a 0 (rawler then gives infinity): 1.0, as rawler
        // does for none. The photo stays readable, and a `wb_preset` still gives it real ones.
        let ok = [r, g, b].iter().all(|k| k.is_finite() && *k > 0.0);
        CamColor {
            xyz2cam,
            wb: if ok { [r, g, b] } else { [1.0; 3] },
            top: clip_levels(raw),
        }
    });
    if let Some(c) = &cam {
        let (_, cam2rgb) = c.matrices();
        img.data
            .par_iter_mut()
            .for_each(|p| *p = cam_to_srgb(*p, c.clipped(*p), c.wb, &cam2rgb));
    }
    Ok(Linear {
        w: img.dim().w,
        h: img.dim().h,
        px: img.data,
        orientation: 1,
        raw: true,
        knots: None,
        cam,
    })
}

/// Where the sensor of `raw` stops in each channel (1.0 = white level), for [`CamColor::top`]: 1.0 or more, or below
/// 0.98 for a body that saturates under the white level rawler lists for it. Read from the sensor data, because a
/// demosaic overshoots at hard edges.
fn clip_levels(raw: &rawler::RawImage) -> [f32; 3] {
    let hist = match &raw.data {
        rawler::rawimage::RawImageData::Integer(d) => sensor_histogram(raw, d),
        rawler::rawimage::RawImageData::Float(d) => sensor_histogram(raw, d),
    };
    let found = hist.map(|h| clip_pile(&h));
    // A sensor's channels stop close together: a pile far under the highest value recorded is the scene's, and a
    // channel without one of its own stops where the others do.
    let highest = found.iter().fold(0.0, |a: f32, f| a.max(f.0));
    let piles = found.map(|(_, p)| p.filter(|l| *l >= 0.95 * highest));
    let level = piles.iter().flatten().fold(0.0, |a: f32, l| a.max(*l));
    let each = piles.map(|p| p.unwrap_or(level));
    if (0.5..0.98).contains(&level) {
        each
    } else {
        each.map(|l| l.max(1.0))
    }
}

/// Bins of [`sensor_histogram`] per 1.0; it holds values up to twice the white level.
const SENSOR_BINS: usize = 4096;

/// Red, green and blue sensor values of the picture area, scaled as rawler's `apply_scaling` does.
fn sensor_histogram<T: Copy + Into<f32> + Sync>(
    raw: &rawler::RawImage,
    data: &[T],
) -> [Vec<u32>; 3] {
    use rawler::rawimage::RawPhotometricInterpretation as Kind;
    let empty = || [(); 3].map(|()| vec![0u32; 2 * SENSOR_BINS]);
    let cfa = match &raw.photometric {
        Kind::Cfa(c) => Some(&c.cfa),
        _ => None,
    };
    let (black, white) = if cfa.is_some() {
        let (b, w) = (
            raw.blacklevel.as_bayer_array(),
            raw.whitelevel.as_bayer_array(),
        );
        (b.to_vec(), w.to_vec())
    } else {
        (raw.blacklevel.as_vec(), raw.whitelevel.as_vec())
    };
    let (left, top, right, bottom) = raw
        .crop_area
        .or(raw.active_area)
        .map_or((0, 0, raw.width, raw.height), |a| {
            (a.p.x, a.p.y, a.p.x + a.d.w, a.p.y + a.d.h)
        });
    data.par_chunks((raw.width * raw.cpp).max(1))
        .enumerate()
        .filter(|(y, _)| (top..bottom).contains(y))
        .fold(empty, |mut h, (y, row)| {
            for (x, px) in row.chunks(raw.cpp).enumerate().take(right).skip(left) {
                for (i, v) in px.iter().enumerate() {
                    // A mosaic has one value a pixel; black and white go by its place in a 2×2 block.
                    let (c, at) = match cfa {
                        Some(f) => (f.color_at(y, x), y % 2 * 2 + x % 2),
                        None => (i, i),
                    };
                    let (b, w) = (black.get(at), white.get(at));
                    let (b, w) = (b.copied().unwrap_or(0.0), w.copied().unwrap_or(1.0));
                    let bin = ((*v).into() - b) / (w - b) * SENSOR_BINS as f32;
                    if let Some(n) = h.get_mut(c).and_then(|h| h.get_mut(bin as usize)) {
                        *n += 1;
                    }
                }
            }
            h
        })
        .reduce(empty, |mut a, b| {
            for (x, y) in a.iter_mut().flatten().zip(b.iter().flatten()) {
                *x += y;
            }
            a
        })
}

/// The level at which one channel's values pile up because the sensor stops there. In a photo that is not clipped the
/// values thin out towards the brightest; where the sensor stops, a slice of 0.2 % holds about as many as the 5 %
/// below it or more. On the samples: 0.7 to 210 times as many where it clips (one channel of 57: 0.2), at most 0.13 where
/// it does not. Gives the highest value too, and `None` when nothing says that the sensor stops.
fn clip_pile(h: &[u32]) -> (f32, Option<f32>) {
    let sum = |a: usize, b: usize| -> u64 {
        h.get(a..b.min(h.len()))
            .map_or(0, |s| s.iter().map(|n| u64::from(*n)).sum())
    };
    // The highest 1 in 100,000 values do not count: hot pixels.
    let few = sum(0, h.len()) / 100_000;
    let mut above = 0;
    let end = h.iter().rposition(|n| {
        above += u64::from(*n);
        above > few
    });
    let end = end.unwrap_or(0);
    let value = |bin: usize| (bin + 1) as f32 / SENSOR_BINS as f32;
    // Sony files smear about 1.7 % past the pile.
    let half = end / 1000;
    let slice = |m: usize| sum(m.saturating_sub(half), m + half + 1);
    let m = (end * 97 / 100..=end).max_by_key(|m| slice(*m));
    let (m, level) = m.map_or((0, 0.0), |m| (m, value(m)));
    let (n, below) = (slice(m), sum(m * 95 / 100, m.saturating_sub(half)));
    // Weak evidence is enough near the white level, where being wrong costs little: a channel is only ever raised to
    // what the others say, so a neutral surface keeps its colour. Lower down it must be plain.
    let need = if level >= 0.85 { 0.25 } else { 1.0 };
    let stops = n > few && level >= 0.5 && n as f32 >= need * below as f32;
    (value(end), stops.then_some(level))
}

impl CamColor {
    /// Linear sRGB → white-balanced camera RGB and back, with rawler's arithmetic (`map_3ch_to_rgb`).
    fn matrices(&self) -> ([[f32; 3]; 3], [[f32; 3]; 3]) {
        use rawler::imgop::matrix::{multiply, normalize, pseudo_inverse};
        let [m0, m1, m2] = self.xyz2cam;
        let rgb2cam = normalize(multiply(
            &[m0, m1, m2, [0.0; 3]],
            &rawler::imgop::xyz::SRGB_TO_XYZ_D65,
        ));
        let [a, b, c, _] = rgb2cam;
        let cam2rgb = pseudo_inverse(rgb2cam).map(|[x, y, z, _]| [x, y, z]);
        ([a, b, c], cam2rgb)
    }

    /// What counts as the white level in each channel: 1.0, or where the sensor stops if that is lower.
    fn white(&self) -> [f32; 3] {
        self.top.map(|t| t.min(1.0))
    }

    /// How far each channel of a camera RGB pixel is clipped, 0..1.
    fn clipped(&self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.white();
        [r / x, g / y, b / z].map(clipped)
    }
}

/// `m · v`.
fn mat3(m: &[[f32; 3]; 3], [r, g, b]: [f32; 3]) -> [f32; 3] {
    m.map(|[x, y, z]| x * r + y * g + z * b)
}

/// One camera RGB pixel (1.0 = sensor white level) to linear sRGB: white balance `wb` with the channels that are
/// clipped by `t` rebuilt ([`rebuild_highlights`]), then the matrix. No upper limit, and no lower one: a colour
/// outside sRGB stays negative until stage 2 clamps it.
fn cam_to_srgb(cam: [f32; 3], t: [f32; 3], wb: [f32; 3], cam2rgb: &[[f32; 3]; 3]) -> [f32; 3] {
    let [r, g, b] = mat3(cam2rgb, rebuild_highlights(cam, t, wb));
    // A clipped green is never the lowest channel, which would read as magenta.
    let g = if t[1] > 0.0 {
        g.max(t[1] * r.min(b))
    } else {
        g
    };
    [r, g, b]
}

/// A `wb_preset` on decoded pixels (S02 §3.5): back through the matrix and the as-shot white balance to camera RGB,
/// then stage 1's own [`cam_to_srgb`] with the preset's coefficients. That is `M · diag(new / as-shot) · M⁻¹` wherever
/// nothing clipped, and a blown pixel is neutral again instead of taking the preset's tint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CamWb {
    /// Linear sRGB → camera RGB (1.0 = `CamColor::white`).
    pub to_cam: [[f32; 3]; 3],
    /// The preset's coefficients for that camera RGB.
    pub wb: [f32; 3],
    /// White-balanced camera RGB → linear sRGB.
    pub to_rgb: [[f32; 3]; 3],
    /// `CamColor::top` in that camera RGB, so at least 1.0.
    pub top: [f32; 3],
}

impl CamWb {
    /// `None` when `wb` is as shot, or cannot be honoured: no matrix, or no usable coefficients.
    pub fn new(lin: &Linear, wb: WbPreset) -> Option<Self> {
        let (kelvin, cam) = (wb_kelvin(wb)?, lin.cam.as_ref()?);
        let [r, g, b, _] = wb_preset_coeffs(Some(&cam.xyz2cam), kelvin)?;
        let (rgb2cam, to_rgb) = cam.matrices();
        let (mut to_cam, [x, y, z], [tr, tg, tb]) = (rgb2cam, cam.white(), cam.top);
        for ((row, k), white) in to_cam.iter_mut().zip(cam.wb).zip([x, y, z]) {
            *row = row.map(|v| v / k / white);
        }
        let ok = to_cam.iter().flatten().all(|v| v.is_finite())
            && cam.wb.iter().all(|k| k.is_finite() && *k > 0.0);
        ok.then_some(Self {
            to_cam,
            wb: [r * x, g * y, b * z],
            to_rgb,
            top: [tr / x, tg / y, tb / z],
        })
    }

    /// Camera RGB of a decoded pixel (1.0 = `CamColor::white`; a rebuilt channel is above it).
    pub fn cam(&self, v: [f32; 3]) -> [f32; 3] {
        mat3(&self.to_cam, v)
    }

    /// `v`, a pixel as decoded, at the preset's white balance, clamped at 0. Its camera values say which channels
    /// clipped, and by how much stage 1 raised them past what the sensor recorded for the as-shot balance. That is
    /// taken back, because they are rebuilt here for the preset's.
    pub fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        let (seen, [tr, tg, tb]) = (self.cam(v), self.top);
        let [r, g, b] = seen;
        let cam = [r * tr / r.max(tr), g * tg / g.max(tg), b * tb / b.max(tb)];
        cam_to_srgb(cam, seen.map(clipped), self.wb, &self.to_rgb).map(|c| c.max(0.0))
    }
}

/// A decoded pixel as the gain step sees it, for what is measured there: clamped at 0, at the preset's balance.
fn balanced(v: [f32; 3], cam: Option<&CamWb>) -> [f32; 3] {
    match cam {
        Some(c) => c.apply(v),
        None => v.map(|x| x.max(0.0)),
    }
}

/// How far a camera value (1.0 = `CamColor::white`) is clipped, 0..1. The sample files of five makers saturate between
/// 0.99 and 1.07 (docs/spikes.md); the ramp below that keeps the change gradual.
fn clipped(c: f32) -> f32 {
    let t = ((c - 0.90) / 0.08).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// White balance of one camera pixel with its channels, clipped by `t` each, raised to what the others say (S02 §3.2a).
/// Never darker. With all three clipped, every channel gets the brightest one: neutral, so a blown sky has no tint.
/// ponytail: each pixel on its own; colour from around the blown area (darktable's "opposed") is the upgrade.
#[doc(hidden)]
pub fn rebuild_highlights(cam: [f32; 3], [tr, tg, tb]: [f32; 3], wb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = [cam[0] * wb[0], cam[1] * wb[1], cam[2] * wb[2]];
    if tr + tg + tb == 0.0 {
        return [r, g, b];
    }
    // What channel `a` and `b` say of the third: their geometric mean, and at least one where the other is clipped too.
    let est =
        |(a, ta): (f32, f32), (b, tb): (f32, f32)| (a * b).max(0.0).sqrt().max(tb * a).max(ta * b);
    let raise = |v: f32, t: f32, to: f32| v + t * (to - v).max(0.0);
    // Red and blue do not pass a green that is not clipped, which would read as magenta.
    let cap = |e: f32| e.min(g) + tg * (e - e.min(g));
    let (pr, pg, pb) = ((r, tr), (g, tg), (b, tb));
    [
        raise(r, tr, cap(est(pg, pb))),
        raise(g, tg, est(pr, pb)),
        raise(b, tb, cap(est(pr, pg))),
    ]
}

/// A JPEG that does not end with its EOI marker `FF D9` was cut short (S02 §3.2, A36). Cameras pad
/// the file with zero bytes after the marker (Sony: up to ~32 KB), so trailing zeros are skipped first.
/// ponytail: looks at the last 256 KiB only; padding longer than that reads as damaged.
fn check_jpeg_end(path: &Path) -> Result<(), RenderError> {
    use std::io::{Read, Seek, SeekFrom};
    let is_jpeg = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
    if !is_jpeg {
        return Ok(());
    }
    let mut f = std::fs::File::open(path).map_err(io_err)?;
    let len = f.metadata().map_err(io_err)?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(256 * 1024)))
        .map_err(io_err)?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail).map_err(io_err)?;
    let end = tail.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    if tail.get(..end).is_some_and(|t| t.ends_with(&[0xFF, 0xD9])) {
        Ok(())
    } else {
        Err(RenderError::DecodeCorrupt)
    }
}

fn decode_image(path: &Path) -> Result<Linear, RenderError> {
    use image::ImageDecoder;
    check_jpeg_end(path)?;
    let mut dec = image::ImageReader::open(path)
        .map_err(io_err)?
        .with_guessed_format()
        .map_err(io_err)?
        .into_decoder()
        .map_err(img_err)?;
    let exif = dec.orientation().map_or(1, |o| o.to_exif());
    let img = image::DynamicImage::from_decoder(dec).map_err(img_err)?;
    // S02 §3.2: 3, 6 and 8 rotate (in stage 5); every other value, mirrored ones included, is unchanged.
    let orientation = match exif {
        o @ (3 | 6 | 8) => u16::from(o),
        _ => 1,
    };
    let (w, h) = (img.width() as usize, img.height() as usize);
    let px = raster_linear(&img);
    drop(img);
    Ok(Linear {
        px,
        w,
        h,
        orientation,
        raw: false,
        knots: None,
        cam: None,
    })
}

/// Rows per strip in [`raster_linear`]: the RGBA f32 copy is held for one strip per worker,
/// never for the whole image.
const RASTER_STRIP_ROWS: u32 = 64;

/// Decoded raster to linear RGB, alpha premultiplied. Converts in strips of
/// [`RASTER_STRIP_ROWS`] rows with `image`'s own per-pixel RGBA f32 converter, so the pixels
/// match a whole-image `into_rgba32f` exactly while peak memory drops by one full RGBA f32 frame.
fn raster_linear(img: &image::DynamicImage) -> Vec<[f32; 3]> {
    let (w, h) = (img.width(), img.height());
    let mut px = vec![[0.0f32; 3]; w as usize * h as usize];
    if w == 0 {
        return px;
    }
    px.par_chunks_mut(w as usize * RASTER_STRIP_ROWS as usize)
        .enumerate()
        .for_each(|(i, out)| {
            let y = i as u32 * RASTER_STRIP_ROWS;
            let rows = RASTER_STRIP_ROWS.min(h - y);
            let strip = img.crop_imm(0, y, w, rows).into_rgba32f();
            for (o, c) in out.iter_mut().zip(strip.as_raw().chunks_exact(4)) {
                if let [r, g, b, a] = c {
                    *o = [*r, *g, *b].map(|x| srgb_decode(x * a));
                }
            }
        });
    px
}

pub(crate) fn srgb_decode(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Quantise to 8 bit (S02 §3.9): `⌊clamp(v,0,1)·255 + 0.5⌋`.
pub fn quantize8(f: &Frame32) -> image::RgbImage {
    let out: Vec<u8> = f.px.iter().flat_map(|v| v.map(to_u8)).collect();
    // The buffer is exactly w·h·3 bytes, so `from_raw` cannot refuse it.
    image::RgbImage::from_raw(f.w as u32, f.h as u32, out).unwrap_or_default()
}

/// Quantise to 16 bit (S02 §3.9), RGB row-major: `⌊clamp(v,0,1)·65535 + 0.5⌋`.
pub fn quantize16(f: &Frame32) -> Vec<u16> {
    f.px.iter().flat_map(|v| v.map(to_u16)).collect()
}

/// One sample of [`quantize16`]; the 16-bit export writes its bytes with it.
pub(crate) fn to_u16(c: f32) -> u16 {
    (c.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}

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
    /// Fields of the document that this file kind cannot honour (S02 §3.10); no pixel changes, no error.
    pub ignored: Vec<&'static str>,
    /// Masks of the document that are not in the picture, and why (S02 §3.3c).
    pub skipped_masks: Vec<crate::local::Skipped>,
}

/// What stages 1–4 leave for stage 5.
pub(crate) struct Staged {
    pub(crate) frame: Frame32,
    pub(crate) info: RenderInfo,
    p: Params,
    knots: Option<Vec<f32>>,
    orientation: u16,
}

/// Stages 1–5 of the file at `arw` up to crop (S02 §3.10): the display-encoded float frame after lens
/// mapping, orientation, rotate, flips, straighten and crop (one resample); no resize, not quantised.
/// `RenderInfo.width`/`height` are the size of that frame.
pub fn frame(
    arw: &Path,
    look: &Look,
    edit: &crate::edit::EditDoc,
    seed: u64,
) -> Result<(Frame32, RenderInfo), RenderError> {
    Ok(geometry_stage(staged(arw, look, edit, seed)?))
}

/// `frame` for a decoded image in hand (S02 §3.10): a RAW or non-RAW `Linear`, no file.
pub fn frame_from_linear(
    lin: Linear,
    look: &Look,
    edit: &crate::edit::EditDoc,
    seed: u64,
) -> (Frame32, RenderInfo) {
    geometry_stage(stages(lin, look, edit, seed))
}

/// Stage 5 up to crop (S02 §3.9): `geometry::apply` skips the resample when it is the identity.
fn geometry_stage(s: Staged) -> (Frame32, RenderInfo) {
    let Staged {
        frame,
        mut info,
        p,
        knots,
        orientation,
    } = s;
    let t = timing::start();
    let knots = crate::lens::in_use(knots.as_deref(), &p, (frame.w, frame.h));
    let frame = crate::geometry::apply(frame, &p.geometry, orientation, knots.as_deref());
    timing::add("geometry", t);
    info.width = frame.w as u32;
    info.height = frame.h as u32;
    (frame, info)
}

fn staged(
    arw: &Path,
    look: &Look,
    edit: &crate::edit::EditDoc,
    seed: u64,
) -> Result<Staged, RenderError> {
    let t = timing::start();
    let lin = decode(arw)?;
    timing::add("decode", t);
    Ok(stages(lin, look, edit, seed))
}

fn stages(lin: Linear, look: &Look, edit: &crate::edit::EditDoc, seed: u64) -> Staged {
    stages_with(lin, look, edit, seed, crate::faces::in_decode)
}

/// `stages` with the face finder given, so that a test can make up its answer.
pub(crate) fn stages_with(
    lin: Linear,
    look: &Look,
    edit: &crate::edit::EditDoc,
    seed: u64,
    find_faces: impl FnOnce(&[[f32; 3]], (usize, usize), u16, f32) -> Vec<[f32; 4]>,
) -> Staged {
    let desat = lin.fades();
    let mut p = crate::edit::resolve(&look.preset, edit);
    p.wb_cam = CamWb::new(&lin, p.wb_preset);
    let Linear {
        mut px,
        w,
        h,
        orientation,
        raw,
        knots,
        cam,
    } = lin;
    let t = timing::start();
    if p.wb_cam.is_none() {
        // Only the way back to camera RGB needs negative values.
        px.par_iter_mut().for_each(|c| *c = c.map(|x| x.max(0.0)));
    }
    // Both act after `wb_preset`, so they are measured at its white balance.
    p.wb_auto = wb_assist(&px, p.auto_wb, p.wb_cam.as_ref());
    // Non-RAW: no camera data, so no auto exposure and no target (S02 §2 item 10).
    let measured_ev = if raw {
        auto_ev_balanced(&px, p.wb_cam.as_ref())
    } else {
        0.0
    };
    // The face and person finders and the masks see the measured exposure as shot, nothing the preset, a slider or a face
    // changes, so the mask of a photo never moves. `Engine::draw` does the same.
    let seen_ev = match &p.wb_cam {
        Some(_) if raw => auto_ev_balanced(&px, None),
        _ => measured_ev,
    };
    let auto_ev = if raw {
        let faces = if measured_ev > 0.0 {
            find_faces(&px, (w, h), orientation, seen_ev)
        } else {
            Vec::new()
        };
        spare_faces(measured_ev, &px, (w, h), p.wb_cam.as_ref(), &faces) + p.exposure_target_ev
    } else {
        0.0
    };
    let total_ev = auto_ev + p.exposure_ev;
    let masked = p.local.iter().any(crate::local::needs_people);
    let people = (masked || p.subject_lift != 0.0)
        .then(|| crate::subject::find(&px, w, h, seen_ev))
        .flatten();
    let subject = people
        .as_ref()
        .filter(|_| p.subject_lift != 0.0)
        .map(|f| (lift_mask(f), p.subject_lift));
    let masks = crate::local::layers(&p.local, &px, w, h, seen_ev, people.as_ref());
    p.local_layers = masks.on;
    let subject_ev = subject.as_ref().map_or(0.0, |s| s.1);
    timing::add("scene_linear", t); // auto EV, auto WB and subject mask are measured in stage 2
    if !p.retouch.is_empty() {
        // Everything is measured on the unpatched pixels, as the preview does (`Engine::draw`); without this the
        // noise and the haze would be measured in `develop_into`, after the patch.
        if p.nr_luma > 0.0 || p.nr_color > 0.0 {
            p.nr_sigma = Some(nr_sigma(&px, w, h));
        }
        if p.dehaze > 0.0 {
            p.haze = haze_map(&px, w, h, p.wb_cam.as_ref()).map(std::sync::Arc::new);
        }
        crate::retouch::apply(&mut px, w, h, &p.retouch);
    }
    let mut ignored = Vec::new();
    if cam.is_none() || (p.wb_preset != WbPreset::AsShot && p.wb_cam.is_none()) {
        ignored.push("basic.wb_preset");
    }
    if !raw {
        ignored.push("normalize.exposure_target_ev");
    }
    if !raw || knots.is_none() {
        ignored.push("optics.distortion");
    }
    let frame = develop_owned(
        px,
        w,
        h,
        ((0, 0), (w as u32, h as u32)),
        auto_ev,
        &p,
        look.lut.as_ref(),
        seed,
        subject.as_ref().map(|(m, e)| (m.as_slice(), *e)),
        1.0,
        desat,
    );
    let info = RenderInfo {
        width: w as u32,
        height: h as u32,
        auto_ev,
        total_ev,
        orientation,
        subject_ev,
        ignored,
        skipped_masks: masks.skipped,
    };
    Staged {
        frame,
        info,
        p,
        knots,
        orientation,
    }
}

/// JPEG quality 90 (S02 §3.9); an encoder error is `E_RENDER_ENCODE`.
#[doc(hidden)]
pub fn encode_jpeg(img: &image::RgbImage) -> Result<Vec<u8>, RenderError> {
    let (w, h) = (u16::try_from(img.width()), u16::try_from(img.height()));
    let (Ok(w), Ok(h)) = (w, h) else {
        return Err(RenderError::Encode); // JPEG sizes are 16 bit
    };
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 90)
        .encode(img, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|_| RenderError::Encode)?;
    Ok(jpeg)
}

/// Render one file to a JPEG at `out` (written to a temp file, then renamed).
/// `seed` makes grain identical between re-exports of the same photo.
pub fn render(
    arw: &Path,
    look: &Look,
    edit: &crate::edit::EditDoc,
    out: &Path,
    max_size: Option<u32>,
    seed: u64,
) -> Result<RenderInfo, RenderError> {
    // One full-resolution render at a time per background permit (S08 item 18).
    let _permit = crate::mem::acquire(crate::mem::Class::Background);
    let (frame, mut info) = geometry_stage(staged(arw, look, edit, seed)?);
    let t = timing::start();
    let frame = match max_size {
        Some(m) => crate::geometry::resize(frame, m),
        None => frame,
    };
    timing::add("resize", t);
    let t = timing::start();
    let out_img = quantize8(&frame);
    timing::add("quantize", t);
    drop(frame);
    let t = timing::start();
    let (ow, oh) = out_img.dimensions();
    let tmp = out.with_extension("jpg.tmp");
    let jpeg = encode_jpeg(&out_img)?;
    let jpeg = crate::exif::with_exif(&jpeg, arw, ow, oh).unwrap_or(jpeg); // ponytail: EXIF is best effort
    let io = |e: std::io::Error| RenderError::Io(e.to_string());
    std::fs::write(&tmp, &jpeg).map_err(io)?;
    std::fs::File::open(&tmp)
        .and_then(|f| f.sync_all())
        .map_err(io)?;
    std::fs::rename(&tmp, out).map_err(io)?;
    timing::add("encode", t); // JPEG encode, EXIF, write and rename
    timing::flush(
        &arw.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    );
    info.width = ow;
    info.height = oh;
    Ok(info)
}

/// Stages 2–4: everything between the linear image and the display-encoded float frame. Pure
/// function of its inputs, so the golden tests can drive it with a synthetic chart. `px` is
/// reused as scratch space. `scale` = rendered width / full width (S02 §2.6).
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
    scale: f32,
) -> Frame32 {
    develop_region(
        px,
        w,
        h,
        (0, 0),
        (w as u32, h as u32),
        auto_ev,
        p,
        lut,
        seed,
        subject,
        scale,
        true,
    )
}

/// The grain seed of a photo from its BLAKE3 hex digest (export and the CLI derive it this way).
pub fn grain_seed(blake3_hex: &str) -> u64 {
    u64::from_str_radix(blake3_hex.get(..16).unwrap_or("0"), 16).unwrap_or(0)
}

/// `develop` on a `w × h` rectangle whose top-left is `origin` in a full image of size `full`
/// (both at `scale`; S02 §3.13). Position-dependent steps use full-image coordinates. `desat` =
/// false skips the highlight desaturation ([`Linear::fades`]).
#[allow(clippy::too_many_arguments)]
pub fn develop_region(
    px: &mut [[f32; 3]],
    w: usize,
    h: usize,
    origin: (u32, u32),
    full: (u32, u32),
    auto_ev: f32,
    p: &Params,
    lut: Option<&Lut>,
    seed: u64,
    subject: Option<(&[f32], f32)>,
    scale: f32,
    desat: bool,
) -> Frame32 {
    let mut out = px.to_vec();
    out.resize(w * h, [0.0; 3]);
    develop_owned(
        out,
        w,
        h,
        (origin, full),
        auto_ev,
        p,
        lut,
        seed,
        subject,
        scale,
        desat,
    )
}

/// The white-balance multipliers of the gain step (S02 §3.5): `auto · wb_gains(temp, tint) · pick`.
pub fn wb_multipliers(p: &Params) -> [f32; 3] {
    wb_multipliers_at(p, p.temp, p.tint)
}

/// `wb_multipliers` with other `temp` and `tint` totals.
pub(crate) fn wb_multipliers_at(p: &Params, temp: f32, tint: f32) -> [f32; 3] {
    let gains = wb_gains(temp, tint);
    let auto = p.wb_auto.unwrap_or([1.0; 3]);
    let pick = [p.wb_pick[0], 1.0, p.wb_pick[1]];
    let mut out = [0.0; 3];
    for (((o, a), g), k) in out.iter_mut().zip(auto).zip(gains).zip(pick) {
        *o = a * g * k;
    }
    out
}

/// `develop_region` on a buffer the caller owns: the frame reuses it, so no second full-size copy
/// is made. A buffer of the wrong length is padded with black or cut to `w × h` first.
#[allow(clippy::too_many_arguments)]
pub(crate) fn develop_owned(
    mut px: Vec<[f32; 3]>,
    w: usize,
    h: usize,
    region: ((u32, u32), (u32, u32)),
    auto_ev: f32,
    p: &Params,
    lut: Option<&Lut>,
    seed: u64,
    subject: Option<(&[f32], f32)>,
    scale: f32,
    desat: bool,
) -> Frame32 {
    px.resize(w * h, [0.0; 3]);
    develop_into(
        &mut px, w, h, region, auto_ev, p, lut, seed, subject, scale, desat,
    );
    Frame32 { px, w, h }
}

/// `develop_region` in place: `px` (exactly `w × h`) ends as the display-encoded frame. `desat` =
/// false skips the highlight desaturation ([`Linear::fades`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn develop_into(
    px: &mut [[f32; 3]],
    w: usize,
    h: usize,
    (origin, full): ((u32, u32), (u32, u32)),
    auto_ev: f32,
    p: &Params,
    lut: Option<&Lut>,
    seed: u64,
    subject: Option<(&[f32], f32)>,
    scale: f32,
    desat: bool,
) {
    debug_assert_eq!(px.len(), w * h);
    let (ox, oy) = (origin.0 as usize, origin.1 as usize);
    let (fw, fh) = (full.0 as usize, full.1 as usize);
    let gain = (auto_ev + p.exposure_ev).exp2();
    let wb = wb_multipliers(p);
    let fast = !exact_math();
    let curve = if fast {
        Sigmoid::new(p.contrast, p.skew).with_table()
    } else {
        Sigmoid::new(p.contrast, p.skew)
    };
    let curves = CurveOps::new(&p.curves_preset, &p.curves_photo);
    let nr = nr_plan(p, p.nr_sigma.unwrap_or([0.0; 3]), scale)
        .map(|_| p.nr_sigma.unwrap_or_else(|| nr_sigma(px, w, h)))
        .and_then(|sigma| nr_plan(p, sigma, scale));
    let hsl_on = p.hsl.iter().any(|a| a.iter().any(|&v| v != 0.0));
    let dehaze = p.dehaze.clamp(0.0, 100.0) / 100.0;
    let haze_own;
    let haze = if dehaze > 0.0 {
        match &p.haze {
            Some(m) => Some(&**m),
            None => {
                haze_own = haze_map(px, w, h, p.wb_cam.as_ref());
                haze_own.as_ref()
            }
        }
    } else {
        None
    };
    let cam = p.wb_cam.as_ref();
    let tone_totals = tone_limits([p.shadows, p.highlights, p.blacks, p.whites]);
    // With a `wb_preset` negative values stay until it is applied.
    let clamp_desat = |c: [f32; 3]| match cam {
        Some(_) => c,
        None => highlight_desat(c.map(|x| x.max(0.0)), desat),
    };

    let local = |i: usize| {
        if p.local_layers.is_empty() {
            return None;
        }
        let (u, y) = (
            ((ox + i % w) as f32 + 0.5) / fw as f32,
            ((oy + i / w) as f32 + 0.5) / fh as f32,
        );
        crate::local::totals(&p.local_layers, u, y)
    };

    // Scene-linear → display-encoded, in place. Stages 2 and 3 are one pass; with
    // `RAWFLOW_TIMINGS` they run as two passes so each can be timed (same per-pixel maths, same bytes).
    // `nr` reads neighbours, so when it runs the clamp and desaturation are a pass of their own first.
    let scene = |i: usize, mut v: [f32; 3]| -> [f32; 3] {
        // Subject lift: extra EV only where the (feathered) person mask is.
        let lift = match subject {
            Some((mask, ev)) if ev != 0.0 => {
                let (u, y) = (
                    (ox + i % w) as f32 / fw as f32,
                    (oy + i / w) as f32 / fh as f32,
                );
                ev * crate::subject::sample(mask, u, y)
            }
            _ => 0.0,
        };
        if let Some(c) = cam {
            v = c.apply(v);
        }
        if let Some(m) = haze {
            let (u, y) = (
                ((ox + i % w) as f32 + 0.5) / fw as f32,
                ((oy + i / w) as f32 + 0.5) / fh as f32,
            );
            v = m.remove(v, u, y, dehaze);
        }
        let mut g = gain * lift.exp2();
        let (mut wb, mut tone, mut sat, mut power) = (wb, tone_totals, p.saturation, 1.0);
        // Masks add to the photo's own values; where none reaches, nothing above changes.
        if let Some([ev, con, hi, sh, wh, bl, temp, tint, s]) = local(i) {
            g *= ev.clamp(-4.0, 4.0).exp2();
            wb = wb_multipliers_at(p, with_local(p.temp, temp), with_local(p.tint, tint));
            power = contrast_power(p.contrast, with_local(p.contrast, con));
            tone = tone_limits([
                with_local(p.shadows, sh),
                with_local(p.highlights, hi),
                with_local(p.blacks, bl),
                with_local(p.whites, wh),
            ]);
            sat = with_local(p.saturation, s);
        }
        let ([a, b, c], [x, y, z]) = (v, wb);
        v = [a * g * x, b * g * y, c * g * z];
        if lift > 0.0 {
            // Brightening reads as paler; give lifted skin back some colour (+15% per EV).
            let l = luma(&v);
            v = v.map(|c| (l + (c - l) * (1.0 + 0.15 * lift)).max(0.0));
        }
        if power != 1.0 {
            let k = (luma(&v).max(1e-6) / 0.18).powf(power - 1.0);
            v = v.map(|c| c * k);
        }
        v = tone_regions(v, tone);
        v = sat_vibrance(v, sat, p.vibrance);
        if hsl_on {
            v = hsl(v, &p.hsl);
        }
        if p.mono > 0.0 {
            let m = 0.35 * v[0] + 0.5 * v[1] + 0.15 * v[2];
            v = v.map(|c| c + (m - c) * p.mono);
        }
        v
    };
    let encode = |c: f32| if fast { srgb_fast(c) } else { srgb_encode(c) };
    let tone = |v: [f32; 3]| {
        let e = curve.apply_rgb(v).map(encode);
        match &curves {
            Some(c) => c.apply(e),
            None => e,
        }
    };
    let nr_on = nr.is_some();
    // With `nr` the prepass below already clamped and desaturated.
    let pre = |c: [f32; 3]| if nr_on { c } else { clamp_desat(c) };
    let t = timing::start();
    if let Some(plan) = &nr {
        px.par_iter_mut().for_each(|c| *c = clamp_desat(*c));
        nr_denoise(px, w, h, plan, cam.is_some());
    }
    if timing::on() {
        px.par_iter_mut()
            .enumerate()
            .for_each(|(i, c)| *c = scene(i, pre(*c)));
        timing::add("scene_linear", t);
        let t = timing::start();
        px.par_iter_mut().for_each(|c| *c = tone(*c));
        timing::add("tone", t);
    } else {
        px.par_iter_mut()
            .enumerate()
            .for_each(|(i, c)| *c = tone(scene(i, pre(*c))));
    }
    let t_display = timing::start();

    if p.clarity != 0.0 {
        clarity(
            px,
            w,
            h,
            (fw.min(fh) / 150).max(2),
            p.clarity,
            p.clarity_edge_aware,
        );
    }

    let lut_s = p.lut_strength.clamp(0.0, 1.5);
    let split = split_colours(&p.split);
    let fade = (p.fade / 100.0 * 0.15).clamp(0.0, 0.15);
    let (cx, cy) = (fw as f32 / 2.0, fh as f32 / 2.0);
    let grain_size = grain_cell(p.grain_size, scale);
    // LUT, split tone, fade and vignette at full-image position `(x, y)`.
    let styled = |x: usize, y: usize, mut v: [f32; 3]| -> [f32; 3] {
        if let (Some(l), true) = (lut, lut_s > 0.0) {
            let t = l.apply(v.map(|c| c.clamp(0.0, 1.0)));
            let ([a, b, c], [x, y, z]) = (v, t);
            v = [
                a + (x - a) * lut_s,
                b + (y - b) * lut_s,
                c + (z - c) * lut_s,
            ];
        }
        if let Some(([sh, mid, hi], bal)) = split {
            let l = luma(&v).clamp(0.0, 1.0);
            let ws = (1.0 - l).powi(2) * (1.0 - bal).clamp(0.0, 2.0);
            let wh = l.powi(2) * (1.0 + bal).clamp(0.0, 2.0);
            // At balance 0 the three weights sum to 1. Midtones off adds 0, last, so those bytes hold.
            let wm = 2.0 * l * (1.0 - l);
            let ([a, b, c], [s0, s1, s2], [m0, m1, m2], [h0, h1, h2]) = (v, sh, mid, hi);
            v = [
                a + s0 * ws + h0 * wh + m0 * wm,
                b + s1 * ws + h1 * wh + m1 * wm,
                c + s2 * ws + h2 * wh + m2 * wm,
            ];
        }
        if fade > 0.0 {
            v = v.map(|c| fade + c * (1.0 - fade));
        }
        if p.vignette != 0.0 {
            let r2 = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)) / (cx * cx + cy * cy);
            let k = (1.0 + p.vignette / 100.0 * 0.6 * r2 * r2.sqrt()).max(0.0);
            v = v.map(|c| c * k);
        }
        v
    };
    let grained = |x: usize, y: usize, mut v: [f32; 3]| -> [f32; 3] {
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
        v
    };
    let sharp = sharpen_plan(p, scale);
    // Each pixel only reads itself here, so the pass writes back into `px`.
    px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y = y + oy;
        for (x, o) in row.iter_mut().enumerate() {
            let v = styled(x + ox, y, *o);
            // `sharpen` sits between the vignette and the grain; it reads neighbours, so with it
            // on the grain is a pass of its own below.
            *o = if sharp.is_some() {
                v
            } else {
                grained(x + ox, y, v)
            };
        }
    });
    if let Some(s) = &sharp {
        sharpen(px, w, h, s);
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = grained(x + ox, y + oy, *o);
            }
        });
    }
    timing::add("display", t_display);
}

/// Per-stage timers (S11 §3.1, §3.5): with `RAWFLOW_TIMINGS=1`, `render` prints one JSON line per
/// stage to stderr, in the fixed order of `STAGES`. Durations are collected per calling thread.
pub(crate) mod timing {
    use std::cell::RefCell;
    use std::sync::OnceLock;
    use std::time::Instant;

    pub const STAGES: [&str; 8] = [
        "decode",
        "scene_linear",
        "tone",
        "display",
        "geometry",
        "resize",
        "quantize",
        "encode",
    ];

    thread_local! {
        static MS: RefCell<[f64; 8]> = const { RefCell::new([0.0; 8]) };
    }

    pub fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var("RAWFLOW_TIMINGS").is_ok_and(|v| v == "1"))
    }

    pub fn start() -> Option<Instant> {
        on().then(Instant::now)
    }

    /// Adds the time since `t` to `stage` (no-op when timers are off).
    pub fn add(stage: &str, t: Option<Instant>) {
        let (Some(t), Some(i)) = (t, STAGES.iter().position(|s| *s == stage)) else {
            return;
        };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        MS.with(|m| {
            if let Some(v) = m.borrow_mut().get_mut(i) {
                *v += ms;
            }
        });
    }

    /// Prints and clears this thread's stage times, labelled with `photo`.
    pub fn flush(photo: &str) {
        if !on() {
            return;
        }
        let ms = MS.with(|m| std::mem::take(&mut *m.borrow_mut()));
        for (stage, ms) in STAGES.iter().zip(ms) {
            eprintln!(
                "{}",
                serde_json::json!({ "stage": stage, "ms": ms, "photo": photo })
            );
        }
    }
}

/// Grain cell size (S02 §3.6): `grain_size` if > 0 else 1; below `scale` 1, `max(size·scale, 1)`.
pub(crate) fn grain_cell(grain_size: f32, scale: f32) -> f32 {
    let size = if grain_size > 0.0 { grain_size } else { 1.0 };
    if scale < 1.0 {
        (size * scale).max(1.0)
    } else {
        size
    }
}

/// The weights of the subject lift, 0..1. Its EV is decided once by `look auto` (and shown in the reason); render only
/// finds the person (S02 §3.3b).
pub(crate) fn lift_mask(p: &crate::subject::People) -> Vec<f32> {
    crate::subject::refine(&p.px, &p.guide, crate::subject::REFINED)
}

pub(crate) fn luma(p: &[f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Blown areas keep the WB tint of the unclipped channels (pink/magenta skies). Fade pixels
/// whose brightest channel is near sensor clip toward neutral. Only for RAWs that `rebuild_highlights` cannot handle.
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
/// `Full`: apply it, limited to about ±20%. `Off`: as shot. Measured at the white balance of `cam`.
pub(crate) fn wb_assist(
    px: &[[f32; 3]],
    mode: crate::look::AutoWb,
    cam: Option<&CamWb>,
) -> Option<[f32; 3]> {
    use crate::look::AutoWb;
    if mode == AutoWb::Off || px.len() < 64 {
        return None;
    }
    let step = 7; // subsample
    let mut e = [0f64; 3];
    for w in px.windows(2).step_by(step) {
        let [a, b] = w else { continue };
        let (a, b) = (balanced(*a, cam), balanced(*b, cam));
        if a.iter()
            .chain(b.iter())
            .any(|&c| !(0.002..0.95).contains(&c))
        {
            continue; // skip clipped and near-black pixels
        }
        for ((ec, x), y) in e.iter_mut().zip(a).zip(b) {
            *ec += ((x - y).abs() as f64).powi(2);
        }
    }
    if e.iter().any(|&v| v <= 0.0) {
        return None;
    }
    let e = e.map(|v| v.sqrt());
    let mean = (e[0] + e[1] + e[2]) / 3.0;
    let mut g: [f32; 3] = e.map(|x| (mean / x) as f32);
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
pub fn wb_gains(temp: f32, tint: f32) -> [f32; 3] {
    let g = [
        (temp / 100.0 * 0.35).exp2(),
        (-tint / 100.0 * 0.25).exp2(),
        (-temp / 100.0 * 0.35).exp2(),
    ];
    let l = luma(&g);
    g.map(|x| x / l)
}

/// A slider's photo value `own` plus what the masks add at a pixel, kept within ±100 or `own` (S02 §3.3c).
fn with_local(own: f32, add: f32) -> f32 {
    (own + add).clamp(own.min(-100.0), own.max(100.0))
}

/// The power on brightness round 0.18 that turns the sigmoid of contrast `own` into the one of `total` (S02 §3.3c).
fn contrast_power(own: f32, total: f32) -> f32 {
    let c = |v: f32| (1.0 + v / 200.0).max(0.05);
    (c(total) / c(own)).clamp(1.0 / 3.0, 3.0)
}

fn bump(z: f32, c: f32, s: f32) -> f32 {
    (-((z - c) / s).powi(2)).exp()
}

/// Centre and width in log2(L/0.18) and EV per slider unit of the tone sliders, in the order of `tone_limits`.
const TONE: [[f32; 3]; 4] = [
    [-2.0, 1.5, 0.015],
    [1.5, 1.2, 0.015],
    [-4.5, 1.5, 0.01],
    [2.8, 1.0, 0.01],
];

/// Where `tone_limits` checks the slope: each slider's steepest points, and between them where two sliders add up.
const TONE_NODES: [f32; TONE_N] = [
    -5.56, -3.44, -3.06, -0.94, 0.4, 0.55, 0.7, 2.09, 2.2, 2.35, 3.3, 3.45,
];
pub(crate) const TONE_N: usize = 12;

/// Minus the slope (EV per EV) one unit of each tone slider has at each node; the shader reads the same numbers.
pub(crate) fn tone_slopes() -> &'static [[f32; 4]; TONE_N] {
    static T: OnceLock<[[f32; 4]; TONE_N]> = OnceLock::new();
    T.get_or_init(|| {
        TONE_NODES.map(|z| TONE.map(|[c, s, ev]| ev * 2.0 * (z - c) / (s * s) * bump(z, c, s)))
    })
}

/// `r`, a slope as a share of its limit, to the factor that keeps it under 1: exactly 1 up to 0.91, then easing.
fn tone_ease(r: f32) -> f32 {
    const Q: f32 = 0.91;
    if r <= Q {
        return 1.0;
    }
    (Q + (1.0 - Q) * (1.0 - (-(r - Q) / (1.0 - Q)).exp())) / r
}

/// The totals `[shadows, highlights, blacks, whites]` of one pixel, scaled down where together they would invert
/// tones (S02 §3.3). Log2 brightness in to log2 brightness out has the slope `1 − Σ (what falls)`, so what falls is
/// held under 0.95: shadows and blacks take at most 0.88, highlights and whites what is left. Any finite totals
/// are safe, so a mask can add its own to the photo's for each pixel.
#[doc(hidden)]
pub fn tone_limits([sh, hi, bl, wh]: [f32; 4]) -> [f32; 4] {
    let falls = tone_slopes().map(|[s, h, b, w]| {
        let at = |t: f32, slope: f32| (t * slope).max(0.0);
        (at(sh, s) + at(bl, b), at(hi, h) + at(wh, w))
    });
    let low = tone_ease(falls.iter().fold(0.0, |r, (l, _)| r.max(l / 0.88)));
    let high = tone_ease(
        falls
            .iter()
            .fold(0.0, |r, (l, h)| r.max(h / (0.95 - low * l))),
    );
    [sh * low, hi * high, bl * low, wh * high]
}

/// Highlights/shadows/whites/blacks as luminance-zoned exposure (EV) in log2(L/0.18) space, from the totals
/// `tone_limits` returns.
#[doc(hidden)]
pub fn tone_regions(v: [f32; 3], [sh, hi, bl, wh]: [f32; 4]) -> [f32; 3] {
    if hi == 0.0 && sh == 0.0 && wh == 0.0 && bl == 0.0 {
        return v;
    }
    let z = (luma(&v).max(1e-6) / 0.18).log2();
    let ev = (sh * bump(z, -2.0, 1.5) + hi * bump(z, 1.5, 1.2)) * 0.015
        + (bl * bump(z, -4.5, 1.5) + wh * bump(z, 2.8, 1.0)) * 0.01;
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
    let c0 = HUE_CENTRES.get(i).copied().unwrap_or(0.0);
    let c1 = if i == 7 {
        360.0
    } else {
        HUE_CENTRES.get(i + 1).copied().unwrap_or(360.0)
    };
    let t = (hue - c0) / (c1 - c0);
    let j = (i + 1) % 8;
    let ([a0, a1, a2], [b0, b1, b2]) = (
        adj.get(i).copied().unwrap_or_default(),
        adj.get(j).copied().unwrap_or_default(),
    );
    let mix = |a: f32, b: f32| a * (1.0 - t) + b * t;
    hue = (hue + mix(a0, b0) / 100.0 * 30.0).rem_euclid(360.0);
    let sat0 = s;
    s = (s * (1.0 + mix(a1, b1) / 100.0)).clamp(0.0, 1.0);
    val *= (mix(a2, b2) / 100.0 * sat0).exp2();
    hsv_to_rgb(hue, s, val)
}

pub(crate) fn rgb_to_hsv(v: [f32; 3], mx: f32, mn: f32) -> (f32, f32, f32) {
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

/// Colour-grading offsets: (shadow, midtone and highlight rgb, balance −1..1), or None when off.
pub(crate) fn split_colours(s: &[f32; 7]) -> Option<([[f32; 3]; 3], f32)> {
    if s[1] == 0.0 && s[3] == 0.0 && s[5] == 0.0 {
        return None;
    }
    let tint = |hue: f32, sat: f32| {
        let c = hsv_to_rgb(hue.rem_euclid(360.0), 1.0, 1.0);
        let l = luma(&c);
        c.map(|x| (x - l) * sat / 100.0 * 0.25)
    };
    let tints = [tint(s[0], s[1]), tint(s[2], s[3]), tint(s[4], s[5])];
    Some((tints, s[6] / 100.0))
}

/// Self-guided filter (He, Sun & Tang 2010) on a `w × h` single-channel plane:
/// preserves strong edges while smoothing flat and textured areas, avoiding halos.
fn guided_self(src: &[f32], w: usize, h: usize, r: usize, eps: f32) -> Vec<f32> {
    let mean_i = box_blur(src, w, h, r);
    let ii: Vec<f32> = src.par_iter().map(|&x| x * x).collect();
    let mean_ii = box_blur(&ii, w, h, r);
    let a: Vec<f32> = mean_ii
        .par_iter()
        .zip(mean_i.par_iter())
        .map(|(&mii, &mi)| {
            let var = (mii - mi * mi).max(0.0);
            var / (var + eps)
        })
        .collect();
    let b: Vec<f32> = mean_i
        .par_iter()
        .zip(a.par_iter())
        .map(|(&mi, &a)| (1.0 - a) * mi)
        .collect();
    let mean_a = box_blur(&a, w, h, r);
    let mean_b = box_blur(&b, w, h, r);
    mean_a
        .par_iter()
        .zip(mean_b.par_iter())
        .zip(src.par_iter())
        .map(|((&ma, &mb), &i)| ma * i + mb)
        .collect()
}

/// Local contrast: add back luminance detail (L − base), strongest in mid-tones.
/// `edge_aware = false` uses box blur (the golden reference); `true` uses a self-guided base layer.
fn clarity(px: &mut [[f32; 3]], w: usize, h: usize, r: usize, amount: f32, edge_aware: bool) {
    let l: Vec<f32> = px.par_iter().map(luma).collect();
    let blur = if edge_aware {
        guided_self(&l, w, h, r, 0.02)
    } else {
        box_blur(&l, w, h, r)
    };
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
        out.par_chunks_mut(w)
            .zip(src.par_chunks(w))
            .for_each(|(row, s)| {
                let at = |i: usize| s.get(i).copied().unwrap_or_default();
                let mut acc: f32 =
                    (0..=r).map(|i| at(i.min(w - 1))).sum::<f32>() + at(0) * r as f32;
                for (x, o) in row.iter_mut().enumerate() {
                    *o = acc / (2 * r + 1) as f32;
                    acc += at((x + r + 1).min(w - 1)) - at(x.saturating_sub(r));
                }
            });
        out
    };
    let transpose = |src: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut t = vec![0f32; w * h];
        t.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
            for (y, c) in col.iter_mut().enumerate() {
                *c = src.get(y * w + x).copied().unwrap_or_default();
            }
        });
        t
    };
    let a = pass(src, w, h);
    let b = pass(&transpose(&a, w, h), h, w);
    transpose(&b, h, w)
}

/// Deterministic per-pixel noise in −1..1.
#[doc(hidden)]
pub fn noise(seed: u64, x: u32, y: u32) -> f32 {
    let mut z = seed ^ ((x as u64) << 32 | y as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// User rotate (90° steps) → straighten (crop to the largest same-aspect rect) → crop.
// ponytail: only preview.rs (until the GPU/preview cluster) and v1-hash tests use this
#[doc(hidden)]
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
    // At least 1×1: a thin strip at a small scale would otherwise straighten to nothing.
    let (ow, oh) = (((w * k) as u32).max(1), ((h * k) as u32).max(1));
    let mut out = image::RgbImage::new(ow, oh);
    let buf: &mut [u8] = &mut out;
    buf.par_chunks_mut(ow as usize * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, o) in row.chunks_exact_mut(3).enumerate() {
                let (dx, dy) = (x as f32 - ow as f32 / 2.0, y as f32 - oh as f32 / 2.0);
                let (sx, sy) = (c * dx - s * dy + w / 2.0, s * dx + c * dy + h / 2.0);
                o.copy_from_slice(&bilinear(src, sx, sy));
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
    let ch = |a: u8, b: u8, c: u8, d: u8| {
        let top = a as f32 * (1.0 - fx) + b as f32 * fx;
        let bot = c as f32 * (1.0 - fx) + d as f32 * fx;
        (top * (1.0 - fy) + bot * fy + 0.5) as u8
    };
    let ([a0, a1, a2], [b0, b1, b2], [c0, c1, c2], [d0, d1, d2]) = (a, b, c, d);
    [ch(a0, b0, c0, d0), ch(a1, b1, c1, d1), ch(a2, b2, c2, d2)]
}

/// EV shift that moves median luminance to 0.18, clamped to ±2 EV, capped so the 99.5th
/// percentile of unclipped pixels stays ≤ 4.0 (2 EV of headroom; the sigmoid rolls it off).
/// P1 capped at 1.0, which meant a frame with bright sky could only be darkened (P3 fix).
/// Stats on a 1/16 subsample, values clamped to 1.
pub fn auto_exposure_ev(px: &[[f32; 3]]) -> f32 {
    auto_ev_balanced(px, None)
}

/// [`auto_exposure_ev`] at the white balance of `cam`.
pub(crate) fn auto_ev_balanced(px: &[[f32; 3]], cam: Option<&CamWb>) -> f32 {
    let mut l: Vec<f32> = px
        .iter()
        .step_by(16)
        .map(|p| luma(&balanced(*p, cam).map(|c| c.min(1.0))))
        .filter(|&v| v < 0.99)
        .collect();
    if l.len() < 100 {
        return 0.0; // ponytail: (almost) everything clipped, leave as shot
    }
    l.sort_unstable_by(f32::total_cmp);
    let at = |i: usize| l.get(i).copied().unwrap_or_default();
    let median = at(l.len() / 2).max(1e-4);
    let p995 = at(l.len() * 995 / 1000).max(1e-4);
    let ev = (0.18 / median).log2().clamp(-2.0, 2.0);
    ev.min((4.0 / p995).log2())
}

/// The scene-linear luminance of skin that automatic exposure brightens up to: what the camera's own JPEGs of the sample
/// photos give the faces that wash out without it (docs/spikes.md, Faces and automatic exposure).
const SKIN_MAX: f32 = 0.30;

/// The measured exposure `ev`, held back before a face washes out (S02 §3.3d): it stops where the brightest of `faces`
/// (fractions of the decode) reaches [`SKIN_MAX`] at the white balance of `cam`, and a small face takes only a part away. Only brightening is taken away, down to as shot.
pub(crate) fn spare_faces(
    ev: f32,
    px: &[[f32; 3]],
    size: (usize, usize),
    cam: Option<&CamWb>,
    faces: &[[f32; 4]],
) -> f32 {
    let held = faces.iter().map(|b| {
        let cap = skin_cap(ev, skin_luma(px, size, cam, *b));
        if cap >= ev {
            return ev;
        }
        let w = crate::faces::main_weight(*b, size);
        ev * (1.0 - w) + cap * w
    });
    held.fold(ev, f32::min)
}

/// `ev` stopped where `skin` reaches [`SKIN_MAX`]; never under 0, never more than `ev`.
fn skin_cap(ev: f32, skin: f32) -> f32 {
    if ev <= 0.0 || skin <= 0.0 {
        return ev;
    }
    ev.min((SKIN_MAX / skin).log2().max(0.0))
}

/// The median luminance as shot of the inner 60% of a face box, where skin is the most of it, on a 48 × 48 grid.
fn skin_luma(
    px: &[[f32; 3]],
    (w, h): (usize, usize),
    cam: Option<&CamWb>,
    [x0, y0, x1, y1]: [f32; 4],
) -> f32 {
    const N: usize = 48;
    let at = |a: f32, b: f32, i: usize, n: usize| {
        let v = a + (b - a) * (0.2 + 0.6 * (i as f32 + 0.5) / N as f32);
        ((v * n as f32).max(0.0) as usize).min(n.saturating_sub(1))
    };
    let mut l: Vec<f32> = (0..N * N)
        .filter_map(|i| px.get(at(y0, y1, i / N, h) * w + at(x0, x1, i % N, w)))
        .map(|p| luma(&balanced(*p, cam)))
        .collect();
    l.sort_unstable_by(f32::total_cmp);
    l.get(l.len() / 2).copied().unwrap_or_default()
}

/// y = x^c / (x^c + k): mid-grey 0.18 → target t (skew moves t), asymptote 1.
/// Applied 60% on the max channel (keeps hue) and 40% per channel (lets highlights go white).
pub struct Sigmoid {
    pub(crate) c: f32,
    pub(crate) k: f32,
    /// `f(x')` at the nodes of the log2-spaced axis (S02 §2 "Speed"); `None` = the exact formula.
    table: Option<Vec<f32>>,
}

/// Sigmoid table axis: `SIG_OCTAVES` octaves from `2^SIG_LO`, `SIG_PER_OCTAVE` cells each, linear
/// inside a cell (the node `k` is `x' = 2^(SIG_LO + k / 128) · (1 + (k % 128) / 128)`), so the
/// lookup needs no `log2`. Outside `2^SIG_LO ..= 16` the exact formula runs.
const SIG_LO: i32 = -28;
const SIG_OCTAVES: usize = 32;
const SIG_PER_OCTAVE: usize = 128;

impl Sigmoid {
    pub fn new(contrast: f32, skew: f32) -> Self {
        let c = 1.5 * (1.0 + contrast / 200.0);
        let t = (0.18 * (skew / 100.0).exp2()).clamp(0.05, 0.5);
        let m = 0.18f32.powf(c);
        Self {
            c,
            k: m * (1.0 - t) / t,
            table: None,
        }
    }

    /// The same curve read from the table (`exact_math` off). Built per render: it depends on contrast and skew.
    #[doc(hidden)]
    pub fn with_table(mut self) -> Self {
        let nodes = SIG_OCTAVES * SIG_PER_OCTAVE + 1;
        let table = (0..nodes)
            .map(|k| {
                let octave = (k / SIG_PER_OCTAVE) as i32 + SIG_LO;
                let m = (k % SIG_PER_OCTAVE) as f32 / SIG_PER_OCTAVE as f32;
                self.apply_exact(2f32.powi(octave) * (1.0 + m))
            })
            .collect();
        self.table = Some(table);
        self
    }

    /// `f(x) = x'^c / (x'^c + k)`, `x' = max(x, 0)`, by the formula.
    #[doc(hidden)]
    pub fn apply_exact(&self, x: f32) -> f32 {
        let xc = x.max(0.0).powf(self.c);
        xc / (xc + self.k)
    }

    /// `f(x)`: from the table when there is one and `x'` is inside its axis, else exact.
    pub fn apply(&self, x: f32) -> f32 {
        if let Some(t) = &self.table {
            let x = x.max(0.0);
            if (1.0 / 268_435_456.0..=16.0).contains(&x) {
                let bits = x.to_bits();
                let octave = (bits >> 23) as i32 - 127;
                let mant = bits & 0x7F_FFFF;
                let q = (octave - SIG_LO) as usize * SIG_PER_OCTAVE + (mant >> 16) as usize;
                let frac = (mant & 0xFFFF) as f32 / 65536.0;
                if let Some(&a) = t.get(q) {
                    let b = t.get(q + 1).copied().unwrap_or(a);
                    return a + (b - a) * frac;
                }
            }
        }
        self.apply_exact(x)
    }
    fn apply_rgb(&self, v: [f32; 3]) -> [f32; 3] {
        let n = v[0].max(v[1]).max(v[2]);
        if n <= 1e-9 {
            return [0.0; 3];
        }
        let r = self.apply(n) / n;
        v.map(|c| 0.6 * c * r + 0.4 * self.apply(c))
    }
}

/// sRGB encode by the formula (S02 §3.6).
pub fn srgb_encode(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// `exact_math` (S02 §2 "Speed"): true makes the pipeline use the formulas instead of the tables.
/// Default false (tables on) from `PIPELINE_VERSION` 4; tests that compare bytes switch it on.
static EXACT_MATH: AtomicBool = AtomicBool::new(false);

/// For tests only.
pub fn set_exact_math(on: bool) {
    EXACT_MATH.store(on, Ordering::Relaxed);
}

pub fn exact_math() -> bool {
    EXACT_MATH.load(Ordering::Relaxed)
}

const SRGB_NODES: usize = 4096;

fn srgb_nodes() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| {
        (0..SRGB_NODES)
            .map(|i| srgb_encode(i as f32 / (SRGB_NODES - 1) as f32))
            .collect()
    })
}

/// sRGB encode from a 4096-entry table over 0..1, linear between entries; input clamped to 0..1.
#[doc(hidden)]
pub fn srgb_encode_table(c: f32) -> f32 {
    let t = c.clamp(0.0, 1.0) * (SRGB_NODES - 1) as f32;
    let i = (t as usize).min(SRGB_NODES - 2);
    let nodes = srgb_nodes();
    let a = nodes.get(i).copied().unwrap_or(0.0);
    let b = nodes.get(i + 1).copied().unwrap_or(a);
    a + (b - a) * (t - i as f32)
}

fn srgb_fast(c: f32) -> f32 {
    srgb_encode_table(c)
}

/// Highlight desaturation (S02 §3.3); `on` = false ([`Linear::fades`]) leaves the pixel as it is.
#[doc(hidden)]
pub fn highlight_desat(v: [f32; 3], on: bool) -> [f32; 3] {
    if on {
        desaturate_highlights(v)
    } else {
        v
    }
}

// ---------- curve (S02 §3.7) ----------

pub(crate) const CURVE_N: usize = 1024;

/// The 1024-entry table of a curve: monotone cubic Hermite (Fritsch–Carlson) in f64 through
/// `points`, sampled at `x = i / 1023`, each entry rounded to f32. Fewer than 2 points, a non-finite
/// value or x values that do not strictly increase: the identity.
#[doc(hidden)]
pub fn curve_table(points: &[[f32; 2]]) -> Vec<f32> {
    let xs: Vec<f64> = points.iter().map(|p| f64::from(p[0])).collect();
    let ys: Vec<f64> = points.iter().map(|p| f64::from(p[1])).collect();
    let n = xs.len();
    let bad = points.iter().flatten().any(|v| !v.is_finite())
        || xs.windows(2).any(|w| !matches!(w, [a, b] if b > a));
    if n < 2 || bad {
        return (0..CURVE_N)
            .map(|i| i as f32 / (CURVE_N - 1) as f32)
            .collect();
    }
    // Secants, then tangents: one-sided at the ends, the mean inside, 0 where the secants disagree in sign.
    let d: Vec<f64> = xs
        .windows(2)
        .zip(ys.windows(2))
        .map(|(x, y)| match (x, y) {
            ([x0, x1], [y0, y1]) => (y1 - y0) / (x1 - x0),
            _ => 0.0,
        })
        .collect();
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
    let mut m: Vec<f64> = (0..n)
        .map(|k| {
            if k == 0 {
                at(&d, 0)
            } else if k == n - 1 {
                at(&d, n - 2)
            } else if at(&d, k - 1) * at(&d, k) <= 0.0 {
                0.0
            } else {
                (at(&d, k - 1) + at(&d, k)) / 2.0
            }
        })
        .collect();
    for k in 0..n - 1 {
        let dk = at(&d, k);
        let (mk, mk1) = (at(&m, k), at(&m, k + 1));
        let (a, b) = if dk == 0.0 {
            (0.0, 0.0)
        } else {
            (mk / dk, mk1 / dk)
        };
        let (mut new_k, mut new_k1) = (mk, mk1);
        if dk == 0.0 {
            (new_k, new_k1) = (0.0, 0.0);
        } else if a * a + b * b > 9.0 {
            let tau = 3.0 / (a * a + b * b).sqrt();
            (new_k, new_k1) = (tau * a * dk, tau * b * dk);
        }
        if let Some(s) = m.get_mut(k) {
            *s = new_k;
        }
        if let Some(s) = m.get_mut(k + 1) {
            *s = new_k1;
        }
    }
    let mut seg = 0;
    (0..CURVE_N)
        .map(|i| {
            let x = i as f64 / (CURVE_N - 1) as f64;
            while seg + 2 < n && x > at(&xs, seg + 1) {
                seg += 1;
            }
            let (x0, x1) = (at(&xs, seg), at(&xs, seg + 1));
            let (y0, y1) = (at(&ys, seg), at(&ys, seg + 1));
            let h = x1 - x0;
            let t = (x - x0) / h;
            let (t2, t3) = (t * t, t * t * t);
            let y = (2.0 * t3 - 3.0 * t2 + 1.0) * y0
                + (t3 - 2.0 * t2 + t) * h * at(&m, seg)
                + (-2.0 * t3 + 3.0 * t2) * y1
                + (t3 - t2) * h * at(&m, seg + 1);
            y as f32
        })
        .collect()
}

/// The table of one channel curve, `None` when the curve is the identity (every point on `y = x`).
pub(crate) fn curve_channel(points: &[[f32; 2]]) -> Option<Vec<f32>> {
    let identity = points.len() < 2
        || points.iter().all(|[x, y]| x == y)
        || points.iter().flatten().any(|v| !v.is_finite())
        || points
            .windows(2)
            .any(|w| !matches!(w, [[a, _], [b, _]] if b > a));
    (!identity).then(|| curve_table(points))
}

fn curve_lookup(table: &[f32], x: f32) -> f32 {
    let s = x.clamp(0.0, 1.0) * (CURVE_N - 1) as f32;
    let i = s as usize;
    let a = table.get(i).copied().unwrap_or(0.0);
    let b = table.get((i + 1).min(CURVE_N - 1)).copied().unwrap_or(a);
    a + (b - a) * (s - i as f32)
}

/// `n` values of the curve at x = i/(n-1), from `curve_table` read with the render's own `curve_lookup`,
/// so a drawn line is the curve the render applies. n = 1: the value at 0; n = 0: empty.
pub(crate) fn curve_samples(points: &[[f32; 2]], n: usize) -> Vec<f32> {
    let t = curve_table(points);
    let last = n.saturating_sub(1).max(1) as f32;
    (0..n).map(|i| curve_lookup(&t, i as f32 / last)).collect()
}

/// The tables of one `Curves` (luma first, then r, g, b); `None` entries are identities.
struct CurveSet {
    luma: Option<Vec<f32>>,
    rgb: [Option<Vec<f32>>; 3],
}

impl CurveSet {
    fn new(c: &crate::look::Curves) -> Option<Self> {
        let set = Self {
            luma: curve_channel(&c.luma),
            rgb: [&c.r, &c.g, &c.b].map(|p| curve_channel(p)),
        };
        (set.luma.is_some() || set.rgb.iter().any(Option::is_some)).then_some(set)
    }

    fn apply(&self, mut v: [f32; 3]) -> [f32; 3] {
        if let Some(t) = &self.luma {
            let y = luma(&v);
            let d = curve_lookup(t, y) - y;
            v = v.map(|c| (c + d).clamp(0.0, 1.0));
        }
        for (c, t) in v.iter_mut().zip(&self.rgb) {
            if let Some(t) = t {
                *c = curve_lookup(t, *c);
            }
        }
        v
    }
}

/// The preset's curves, then the photo's (S02 §3.7), or `None` when every channel is the identity.
struct CurveOps(Vec<CurveSet>);

impl CurveOps {
    fn new(preset: &crate::look::Curves, photo: &crate::look::Curves) -> Option<Self> {
        let sets: Vec<CurveSet> = [preset, photo]
            .into_iter()
            .filter_map(CurveSet::new)
            .collect();
        (!sets.is_empty()).then_some(Self(sets))
    }

    fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        self.0.iter().fold(v, |v, s| s.apply(v))
    }
}

/// `curve` on one display-encoded pixel: the preset's curves, then the photo's.
#[doc(hidden)]
pub fn apply_curves(
    preset: &crate::look::Curves,
    photo: &crate::look::Curves,
    v: [f32; 3],
) -> [f32; 3] {
    CurveOps::new(preset, photo).map_or(v, |c| c.apply(v))
}

// ---------- detail.nr (S02 §3.4) ----------
// À-trous B3-spline wavelet shrinkage (Starck & Murtagh, "Astronomical Image and Data Analysis",
// textbook maths; rawflow's own code) on √RGB in opponent planes, with an unbiased inverse.

/// B3-spline taps of one à-trous step.
const B3: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
/// Noise σ of each à-trous detail band for unit white noise (B3 spline; Starck & Murtagh).
const BAND: [f32; 5] = [0.890, 0.201, 0.086, 0.042, 0.021];
/// Luma strength per full-resolution level; level 0 is `1 − detail/100`.
const LUMA_W: [f32; 4] = [1.0, 0.8, 0.6, 0.4];
/// Levels of the full-resolution transform.
pub const NR_LEVELS: usize = 5;

/// One à-trous level: the hole `step` (in rendered pixels) and the soft threshold of Y, C1, C2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NrLevel {
    pub step: usize,
    pub t: [f32; 3],
}

/// What `detail.nr` runs at one scale: its levels and the variance the inverse adds back per channel.
#[derive(Debug, Clone, PartialEq)]
pub struct NrPlan {
    pub levels: Vec<NrLevel>,
    pub var: [f32; 3],
}

/// √ of a clamped pixel in opponent planes `Y = (r+g+b)/3`, `C1 = (r−b)/2`, `C2 = (2g−r−b)/4`.
fn nr_opp(v: [f32; 3]) -> [f32; 3] {
    nr_planes(v.map(|c| c.max(0.0).sqrt()))
}

fn nr_planes([r, g, b]: [f32; 3]) -> [f32; 3] {
    [(r + g + b) / 3.0, (r - b) / 2.0, (2.0 * g - r - b) / 4.0]
}

/// The opponent planes back to √RGB.
fn nr_rgb([y, a, b]: [f32; 3]) -> [f32; 3] {
    [
        y + a - 2.0 * b / 3.0,
        y + 4.0 * b / 3.0,
        y - a - 2.0 * b / 3.0,
    ]
}

/// Noise σ of the Y, C1, C2 planes of a whole decode (S02 §3.4): the median of |finest à-trous band|
/// / 0.6745 / `BAND[0]`, over every 4th pixel of every 4th row (coordinates clamped). Measured
/// once per photo on the full decode, like auto EV, so every rectangle and scale shares it.
pub fn nr_sigma(px: &[[f32; 3]], w: usize, h: usize) -> [f32; 3] {
    if w == 0 || h == 0 {
        return [0.0; 3];
    }
    let at = |x: i64, y: i64| -> [f32; 3] {
        let (x, y) = (x.clamp(0, w as i64 - 1), y.clamp(0, h as i64 - 1));
        nr_opp(
            px.get(y as usize * w + x as usize)
                .copied()
                .unwrap_or_default(),
        )
    };
    let d: Vec<[f32; 3]> = (0..h.div_ceil(4))
        .into_par_iter()
        .flat_map_iter(|yy| {
            let y = (yy * 4) as i64;
            (0..w.div_ceil(4)).map(move |xx| {
                let x = (xx * 4) as i64;
                let mut s = [0f32; 3];
                for (j, kj) in B3.iter().enumerate() {
                    let mut row = [0f32; 3];
                    for (i, ki) in B3.iter().enumerate() {
                        let v = at(x + i as i64 - 2, y + j as i64 - 2);
                        for (r, c) in row.iter_mut().zip(v) {
                            *r += ki * c;
                        }
                    }
                    for (a, r) in s.iter_mut().zip(row) {
                        *a += kj * r;
                    }
                }
                let c = at(x, y);
                let mut e = [0f32; 3];
                for ((e, c), s) in e.iter_mut().zip(c).zip(s) {
                    *e = (c - s).abs();
                }
                e
            })
        })
        .collect();
    [0, 1, 2].map(|k| {
        let mut v: Vec<f32> = d.iter().filter_map(|e| e.get(k).copied()).collect();
        let n = v.len() / 2;
        let m = v.select_nth_unstable_by(n, f32::total_cmp).1;
        *m / 0.6745 / BAND[0]
    })
}

/// `E[min(|X|, τ)²]` for a standard normal `X`: the share of a noise band's variance a soft
/// threshold at `τσ` removes.
fn removed_share(tau: f32) -> f32 {
    if tau <= 0.0 {
        return 0.0;
    }
    let t = f64::from(tau);
    // erf by Abramowitz & Stegun 7.1.26 (|error| < 1.5e-7).
    let z = t / std::f64::consts::SQRT_2;
    let k = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = k
        * (0.254_829_592
            + k * (-0.284_496_736
                + k * (1.421_413_741 + k * (-1.453_152_027 + k * 1.061_405_429))));
    let cdf = 0.5 * (2.0 - poly * (-z * z).exp());
    let pdf = (-t * t / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
    ((2.0 * cdf - 1.0) - 2.0 * t * pdf + 2.0 * t * t * (1.0 - cdf)) as f32
}

/// The plan of `detail.nr` at `scale` (S02 §3.4); `None` when both amounts are 0 or no level is
/// left. Below `scale = 1` the `n = round(log2(1/scale))` finest full-resolution levels are
/// dropped (a box downscale already averaged that noise away), the rest keep their strengths and
/// the noise σ scales by `scale`.
pub fn nr_plan(p: &Params, sigma: [f32; 3], scale: f32) -> Option<NrPlan> {
    let luma = p.nr_luma.clamp(0.0, 100.0) / 100.0 * 3.0;
    let color = p.nr_color.clamp(0.0, 100.0) / 100.0 * 4.0;
    if luma <= 0.0 && color <= 0.0 {
        return None;
    }
    let s = scale.clamp(1e-6, 1.0);
    let skip = NR_LEVELS - nr_level_count(scale);
    let detail = p.nr_detail.clamp(0.0, 100.0) / 100.0;
    let mut var = [0f32; 3];
    let levels: Vec<NrLevel> = (0..NR_LEVELS - skip)
        .map(|j| {
            let f = j + skip;
            let wl = if f == 0 {
                1.0 - detail
            } else {
                LUMA_W.get(f - 1).copied().unwrap_or(0.0)
            };
            let k = [luma * wl, color, color];
            let band = BAND.get(j).copied().unwrap_or(0.0);
            let mut t = [0f32; 3];
            for c in 0..3 {
                let sb = sigma.get(c).copied().unwrap_or(0.0) * s * band;
                let kc = k.get(c).copied().unwrap_or(0.0);
                if let (Some(tc), Some(vc)) = (t.get_mut(c), var.get_mut(c)) {
                    *tc = kc * sb;
                    *vc += sb * sb * removed_share(kc);
                }
            }
            NrLevel { step: 1 << j, t }
        })
        .collect();
    if levels.is_empty() {
        return None;
    }
    // Opponent variances to √RGB channels (planes taken as independent).
    let [vy, v1, v2] = var;
    let rb = vy + v1 + 4.0 / 9.0 * v2;
    Some(NrPlan {
        levels,
        var: [rb, vy + 16.0 / 9.0 * v2, rb],
    })
}

/// Levels `detail.nr` runs at `scale`.
fn nr_level_count(scale: f32) -> usize {
    let s = scale.clamp(1e-6, 1.0);
    NR_LEVELS - ((1.0 / s).log2().round().max(0.0) as usize).min(NR_LEVELS)
}

/// How far `detail.nr` reads from a pixel at `scale`, in rendered pixels: `2·(2^levels − 1)`
/// (62 at `scale = 1`). The preview margin (S03 §3.3) includes it.
pub fn nr_reach(scale: f32) -> usize {
    2 * ((1usize << nr_level_count(scale)) - 1)
}

/// The steps and thresholds of `detail.nr` for `p` at `scale` with noise `sigma` (tests and the GPU).
#[doc(hidden)]
pub fn nr_levels(p: &Params, sigma: [f32; 3], scale: f32) -> Vec<NrLevel> {
    nr_plan(p, sigma, scale).map_or_else(Vec::new, |n| n.levels)
}

/// `detail.nr` alone, in place, on clamped scene-linear pixels (S02 §3.4); the noise σ is
/// `p.nr_sigma`, or measured on `px` when unset.
#[doc(hidden)]
pub fn denoise(px: &mut [[f32; 3]], w: usize, h: usize, p: &Params, scale: f32) {
    let sigma = p.nr_sigma.unwrap_or_else(|| nr_sigma(px, w, h));
    if let Some(plan) = nr_plan(p, sigma, scale) {
        nr_denoise(px, w, h, &plan, false);
    }
}

fn soft(d: f32, t: f32) -> f32 {
    d.signum() * (d.abs() - t).max(0.0)
}

/// Wavelet shrinkage on clamped, desaturated scene-linear pixels (S02 §3.4), in place. Each level
/// sums rows then columns in a fixed order (the GPU's order), so thread count does not matter. `signed` keeps the
/// sign of the root and of the square, for pixels whose `wb_preset` is still to come.
fn nr_denoise(px: &mut [[f32; 3]], w: usize, h: usize, plan: &NrPlan, signed: bool) {
    if w == 0 || h == 0 {
        return;
    }
    let opp = |v: &[f32; 3]| {
        if signed {
            nr_planes(v.map(|c| c.abs().sqrt().copysign(c)))
        } else {
            nr_opp(*v)
        }
    };
    let mut c: Vec<[f32; 3]> = px.par_iter().map(opp).collect();
    // `px` holds the sum of the shrunk bands from here on.
    px.par_iter_mut().for_each(|v| *v = [0.0; 3]);
    let mut tmp = vec![[0f32; 3]; w * h];
    for lv in &plan.levels {
        let st = lv.step as i64;
        tmp.par_chunks_mut(w)
            .zip(c.par_chunks(w))
            .for_each(|(out, row)| {
                for (x, o) in out.iter_mut().enumerate() {
                    let mut a = [0f32; 3];
                    for (i, k) in B3.iter().enumerate() {
                        let xx = (x as i64 + (i as i64 - 2) * st).clamp(0, w as i64 - 1) as usize;
                        let v = row.get(xx).copied().unwrap_or_default();
                        for (a, v) in a.iter_mut().zip(v) {
                            *a += k * v;
                        }
                    }
                    *o = a;
                }
            });
        // Columns, written in place: a pixel's new smooth value reads `tmp` around it and only its
        // own old `c`.
        let tmp = &tmp;
        c.par_chunks_mut(w)
            .zip(px.par_chunks_mut(w))
            .enumerate()
            .for_each(|(y, (crow, arow))| {
                for (x, (cv, av)) in crow.iter_mut().zip(arow.iter_mut()).enumerate() {
                    let mut s = [0f32; 3];
                    for (j, k) in B3.iter().enumerate() {
                        let yy = (y as i64 + (j as i64 - 2) * st).clamp(0, h as i64 - 1) as usize;
                        let v = tmp.get(yy * w + x).copied().unwrap_or_default();
                        for (s, v) in s.iter_mut().zip(v) {
                            *s += k * v;
                        }
                    }
                    for ((cc, ss), (aa, t)) in cv.iter_mut().zip(s).zip(av.iter_mut().zip(lv.t)) {
                        *aa += soft(*cc - ss, t);
                        *cc = ss;
                    }
                }
            });
    }
    px.par_iter_mut().zip(c.par_iter()).for_each(|(v, cl)| {
        let o = nr_rgb([cl[0] + v[0], cl[1] + v[1], cl[2] + v[2]]);
        *v = [0, 1, 2].map(|k| {
            let x = o.get(k).copied().unwrap_or(0.0);
            let sq = if signed {
                x * x.abs()
            } else {
                x.max(0.0) * x.max(0.0)
            };
            sq + plan.var.get(k).copied().unwrap_or(0.0)
        });
    });
}

// ---------- detail.dehaze (S02 §3.4a) ----------

/// The `detail.dehaze` map of one photo, measured once on the full decode (like `nr_sigma`), so a
/// preview rectangle and the export remove the same haze. Haze model `I = J·t + A·(1 − t)` (Koschmieder);
/// `t` comes from the dark channel of `I/A` (after He et al. 2009), refined by a guided filter on luma
/// whose smoothed coefficients are kept at map resolution and applied per full-resolution pixel
/// (He & Sun's fast guided filter). rawflow's own formulas and constants.
#[derive(Debug, Clone, PartialEq)]
pub struct HazeMap {
    /// Airlight colour `A`, scene-linear before exposure.
    pub air: [f32; 3],
    /// Map size; `ab` holds the guided filter's `(ā, b̄)` per map pixel, rows top to bottom.
    pub w: usize,
    pub h: usize,
    pub ab: Vec<[f32; 2]>,
}

/// Lowest transmission: the most a pixel's distance from the airlight is multiplied (1 / 0.3).
const HAZE_T_MIN: f32 = 0.3;

/// Running filter of radius `r` along rows then columns, edges clamped: the mean, or the min.
fn haze_filter(src: &[f32], w: usize, h: usize, r: usize, min: bool) -> Vec<f32> {
    let pass = |s: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut o = vec![0f32; w * h];
        for (row, out) in s.chunks(w).zip(o.chunks_mut(w)) {
            for (x, v) in out.iter_mut().enumerate() {
                let win = row
                    .get(x.saturating_sub(r)..=(x + r).min(w - 1))
                    .unwrap_or(&[]);
                *v = if min {
                    win.iter().copied().fold(f32::MAX, f32::min)
                } else {
                    win.iter().sum::<f32>() / win.len().max(1) as f32
                };
            }
        }
        o
    };
    let turn = |s: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut o = vec![0f32; w * h];
        for (y, row) in s.chunks(w).enumerate() {
            for (x, &v) in row.iter().enumerate() {
                if let Some(t) = o.get_mut(x * h + y) {
                    *t = v;
                }
            }
        }
        o
    };
    let a = pass(src, w, h);
    let b = pass(&turn(&a, w, h), h, w);
    turn(&b, h, w)
}

/// The haze map of a full decode `px` (`w × h`) at the white balance of `cam`, where the haze is removed: its airlight
/// is neutral, so another balance would leave a cast. None for an empty or black image.
pub fn haze_map(px: &[[f32; 3]], w: usize, h: usize, cam: Option<&CamWb>) -> Option<HazeMap> {
    // Box-average to a map whose long side is at most 768 pixels.
    let k = w.max(h).div_ceil(768).max(1);
    let (mw, mh) = (w / k, h / k);
    if mw < 4 || mh < 4 {
        return None;
    }
    let m: Vec<[f32; 3]> = (0..mw * mh)
        .into_par_iter()
        .map(|i| {
            let (mx, my) = (i % mw, i / mw);
            let mut s = [0f32; 3];
            for y in my * k..(my + 1) * k {
                for c in px.get(y * w + mx * k..y * w + (mx + 1) * k).unwrap_or(&[]) {
                    for (a, v) in s.iter_mut().zip(balanced(*c, cam)) {
                        *a += v;
                    }
                }
            }
            s.map(|v| v / (k * k) as f32)
        })
        .collect();
    let r = (mw.min(mh) / 40).max(2);
    // Airlight: the mean colour of the 0.1% of map pixels with the highest min-filtered dark channel.
    let dark: Vec<f32> = m.iter().map(|c| c[0].min(c[1]).min(c[2])).collect();
    let dark = haze_filter(&dark, mw, mh, r / 2, true);
    let mut sorted = dark.clone();
    let n = sorted.len() - 1 - sorted.len() / 1000;
    let thr = *sorted.select_nth_unstable_by(n, f32::total_cmp).1;
    let (mut air, mut cnt) = ([0f64; 3], 0f64);
    for (c, _) in m.iter().zip(&dark).filter(|(_, &d)| d >= thr) {
        for (a, v) in air.iter_mut().zip(c) {
            *a += f64::from(*v);
        }
        cnt += 1.0;
    }
    let mut air = air.map(|v| (v / cnt.max(1.0)) as f32);
    if !air.iter().all(|&a| a > 1e-6) {
        return None;
    }
    // Neutral airlight: a coloured one shifts hue (a blue sky turned mint).
    let y = luma(&air);
    air = [y; 3];
    // Dark channel of I/A, min-filtered then box-blurred, refined by a guided filter on luma.
    let la = luma(&air);
    let d: Vec<f32> = m
        .iter()
        .map(|c| {
            (c[0] / air[0])
                .min(c[1] / air[1])
                .min(c[2] / air[2])
                .max(0.0)
        })
        .collect();
    let d = haze_filter(
        &haze_filter(&d, mw, mh, (r / 4).max(1), true),
        mw,
        mh,
        r,
        false,
    );
    let g: Vec<f32> = m.iter().map(|c| luma(c) / la).collect();
    let mean = |v: &[f32]| haze_filter(v, mw, mh, r, false);
    let (mg, md) = (mean(&g), mean(&d));
    let gd: Vec<f32> = g.iter().zip(&d).map(|(a, b)| a * b).collect();
    let gg: Vec<f32> = g.iter().map(|a| a * a).collect();
    let (mgd, mgg) = (mean(&gd), mean(&gg));
    let a: Vec<f32> = (0..mw * mh)
        .map(|i| {
            let (mg, md) = (
                mg.get(i).copied().unwrap_or(0.0),
                md.get(i).copied().unwrap_or(0.0),
            );
            let cov = mgd.get(i).copied().unwrap_or(0.0) - mg * md;
            let var = mgg.get(i).copied().unwrap_or(0.0) - mg * mg;
            cov / (var + 1e-3)
        })
        .collect();
    let b: Vec<f32> = (0..mw * mh)
        .map(|i| {
            md.get(i).copied().unwrap_or(0.0)
                - a.get(i).copied().unwrap_or(0.0) * mg.get(i).copied().unwrap_or(0.0)
        })
        .collect();
    let (a, b) = (mean(&a), mean(&b));
    Some(HazeMap {
        air,
        w: mw,
        h: mh,
        ab: a.into_iter().zip(b).map(|(a, b)| [a, b]).collect(),
    })
}

impl HazeMap {
    /// `(ā, b̄)` at a pixel centre `(u, v)` in 0..1 of the full image, bilinear, edges clamped.
    pub fn at(&self, u: f32, v: f32) -> [f32; 2] {
        let (w, h) = (self.w as f32, self.h as f32);
        let x = (u * w - 0.5).clamp(0.0, w - 1.0);
        let y = (v * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let g = |xx: usize, yy: usize| self.ab.get(yy * self.w + xx).copied().unwrap_or([0.0; 2]);
        let mix =
            |p: [f32; 2], q: [f32; 2], t: f32| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
        mix(
            mix(g(x0, y0), g(x1, y0), fx),
            mix(g(x0, y1), g(x1, y1), fx),
            fy,
        )
    }

    /// Remove haze at strength `s` (0..1) from scene-linear `c` at pixel centre `(u, v)`.
    pub fn remove(&self, c: [f32; 3], u: f32, v: f32, s: f32) -> [f32; 3] {
        let [a, b] = self.at(u, v);
        let d = (a * luma(&c) / luma(&self.air) + b).clamp(0.0, 1.0);
        let t = (1.0 - 0.95 * s * d).max(HAZE_T_MIN);
        let mut out = [0f32; 3];
        for ((o, x), air) in out.iter_mut().zip(c).zip(self.air) {
            *o = ((x - air * (1.0 - t)) / t).max(0.0);
        }
        out
    }
}

// ---------- detail.sharpen (S02 §3.8) ----------

/// Gaussian taps `−k..k`, `k = min(⌈3σ⌉, 9)`, `σ = radius · scale`, normalised to sum 1; `None` when `σ < 0.3`.
#[doc(hidden)]
pub fn sharpen_kernel(radius: f32, scale: f32) -> Option<Vec<f32>> {
    let sigma = radius * scale;
    if sigma.is_nan() || sigma < 0.3 {
        return None;
    }
    let k = ((3.0 * sigma).ceil() as i64).min(9);
    let taps: Vec<f32> = (-k..=k)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = taps.iter().sum();
    Some(taps.into_iter().map(|t| t / sum).collect())
}

struct SharpenPlan {
    kernel: Vec<f32>,
    /// `amount / 100`.
    amount: f32,
    /// The masking threshold `0.08 · masking / 100`; 0 = no masking.
    threshold: f32,
}

fn sharpen_plan(p: &Params, scale: f32) -> Option<SharpenPlan> {
    let amount = p.sharpen_amount.clamp(0.0, 100.0);
    if amount <= 0.0 {
        return None;
    }
    Some(SharpenPlan {
        kernel: sharpen_kernel(p.sharpen_radius, scale)?,
        amount: amount / 100.0,
        threshold: 0.08 * p.sharpen_masking.clamp(0.0, 100.0) / 100.0,
    })
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let u = ((x - a) / (b - a)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Unsharp mask on `Y`, display-encoded, in place (not clamped before, clamped to 0..1 after).
fn sharpen(px: &mut [[f32; 3]], w: usize, h: usize, s: &SharpenPlan) {
    if w == 0 || h == 0 {
        return;
    }
    let k = s.kernel.len() / 2;
    let y: Vec<f32> = px.par_iter().map(luma).collect();
    let mut tmp = vec![0f32; w * h];
    tmp.par_chunks_mut(w)
        .zip(y.par_chunks(w))
        .for_each(|(out, row)| {
            for (x, o) in out.iter_mut().enumerate() {
                let mut acc = 0f32;
                for (j, wt) in s.kernel.iter().enumerate() {
                    let xx = (x + j).saturating_sub(k).min(w - 1);
                    acc += wt * row.get(xx).copied().unwrap_or_default();
                }
                *o = acc;
            }
        });
    let mut blur = vec![0f32; w * h];
    blur.par_chunks_mut(w).enumerate().for_each(|(yy, out)| {
        for (x, o) in out.iter_mut().enumerate() {
            let mut acc = 0f32;
            for (j, wt) in s.kernel.iter().enumerate() {
                let row = (yy + j).saturating_sub(k).min(h - 1);
                acc += wt * tmp.get(row * w + x).copied().unwrap_or_default();
            }
            *o = acc;
        }
    });
    px.par_iter_mut()
        .zip(y.par_iter().zip(blur.par_iter()))
        .for_each(|(v, (&y0, &b))| {
            let d = y0 - b;
            let m = if s.threshold > 0.0 {
                smoothstep(s.threshold, 2.0 * s.threshold, d.abs())
            } else {
                1.0
            };
            let add = 1.5 * s.amount * m * d;
            *v = v.map(|c| (c + add).clamp(0.0, 1.0));
        });
}

/// The sharpening of a photo that `geometry::resize` made smaller (S08 §2.3): it gives back most of what the
/// `Triangle` filter takes. Filter and sharpening together (`sinc²(f) · (1 + 0.45·(1 − e^(−2π²·0.6²·f²)))`) never
/// exceed 1 at any frequency, so no detail gets stronger than it was.
pub(crate) fn sharpen_shrunk(f: &mut Frame32) {
    let p = Params {
        sharpen_amount: 30.0,
        sharpen_radius: 0.6,
        ..Default::default()
    };
    if let Some(plan) = sharpen_plan(&p, 1.0) {
        sharpen(&mut f.px, f.w, f.h, &plan);
    }
}

// ---------- grey-point picker (S02 §3.5) ----------

/// The `[G/R, G/B]` gains that make the 5×5 mean around `(u, v)` (0..1 of the decoded frame) grey,
/// measured after `wb_preset` and `auto · wb_gains` only (no pick, exposure, lift, desaturation or `nr`).
pub fn pick_white(lin: &Linear, p: &Params, u: f32, v: f32) -> Result<[f32; 2], RenderError> {
    let (w, h) = (lin.w, lin.h);
    if w == 0 || h == 0 {
        return Err(RenderError::PickUnusable);
    }
    let at = |t: f32, n: usize| ((t.clamp(0.0, 1.0) * n as f32) as usize).min(n - 1) as i64;
    let (cx, cy) = (at(u, w), at(v, h));
    let gains = wb_gains(p.temp, p.tint);
    let auto = p.wb_auto.unwrap_or([1.0; 3]);
    let cam = CamWb::new(lin, p.wb_preset);
    let mut mean = [0f32; 3];
    for dy in -2..=2i64 {
        for dx in -2..=2i64 {
            let x = (cx + dx).clamp(0, w as i64 - 1) as usize;
            let y = (cy + dy).clamp(0, h as i64 - 1) as usize;
            let c = balanced(
                lin.px.get(y * w + x).copied().unwrap_or_default(),
                cam.as_ref(),
            );
            for (((m, c), g), a) in mean.iter_mut().zip(c).zip(gains).zip(auto) {
                *m += c * (a * g) / 25.0;
            }
        }
    }
    if mean
        .iter()
        .any(|&m| m.is_nan() || !(1e-4..=0.98).contains(&m))
    {
        return Err(RenderError::PickUnusable);
    }
    let [r, g, b] = mean;
    Ok([(g / r).clamp(0.25, 4.0), (g / b).clamp(0.25, 4.0)])
}

pub(crate) fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// S02-A85: a face stops the brightening and does nothing else.
    #[test]
    fn s02_a85_the_brightest_face_stops_the_brightening() {
        let (w, h) = (200usize, 100usize);
        // A dark photo with three "faces" of flat skin, with eyes and a mouth in a few pixels.
        let boxes = [
            [0.1, 0.2, 0.2, 0.4],
            [0.4, 0.2, 0.5, 0.4],
            [0.7, 0.2, 0.8, 0.4],
        ];
        let photo = |skin: [f32; 3]| -> Vec<[f32; 3]> {
            let mut px = vec![[0.02f32; 3]; w * h];
            for (i, p) in px.iter_mut().enumerate() {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                for ([x0, y0, x1, y1], s) in boxes.iter().zip(skin) {
                    if (*x0..*x1).contains(&x) && (*y0..*y1).contains(&y) {
                        *p = if i % 7 == 0 { [0.001; 3] } else { [s; 3] };
                    }
                }
            }
            px
        };
        let ev = |skin, ev, faces: &[[f32; 4]]| spare_faces(ev, &photo(skin), (w, h), None, faces);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} {b}");
        near(ev([0.15, 0.05, 0.05], 2.0, &boxes), 1.0);
        // Whatever the order, the brightest one counts.
        near(ev([0.05, 0.05, 0.15], 2.0, &boxes), 1.0);
        // Skin that stays under the limit, and no face at all: the same bits.
        for (skin, e, faces) in [
            (0.07, 2.0, &boxes[..]),
            (0.15, 0.9, &boxes),
            (0.9, 1.7, &[]),
        ] {
            assert_eq!(ev([skin; 3], e, faces).to_bits(), f32::to_bits(e));
        }
        // Never under as shot, and a photo that is darkened anyway is left alone.
        assert_eq!(ev([0.9; 3], 1.5, &boxes), 0.0);
        for e in [0.0f32, -0.7] {
            assert_eq!(ev([0.9; 3], e, &boxes).to_bits(), e.to_bits());
        }
        // Boxes over the edge or without area, black skin and no pixels are answers too.
        let odd = [[-0.5, -0.5, 1.5, 1.5], [0.5; 4], [2.0, 2.0, 3.0, 3.0]];
        assert_eq!(ev([0.01; 3], 2.0, &odd), 2.0);
        assert_eq!(ev([0.0; 3], 2.0, &boxes), 2.0);
        assert_eq!(spare_faces(2.0, &[], (0, 0), None, &boxes), 2.0);
    }

    /// S02-A85: a small lit face does not take the light from a larger dark one, and alone it takes only a part.
    #[test]
    fn s02_a85_a_small_lit_face_does_not_darken_the_photo() {
        let (w, h) = (600usize, 600usize);
        let ev = |faces: &[(f32, f32, f32)]| {
            let found: Vec<_> = faces
                .iter()
                .map(|&(x, side, _)| crate::faces::Face {
                    bbox: [x, 0.1, x + side, 0.1 + side],
                    score: 0.9,
                    eyes: [(0.0, 0.0); 2],
                })
                .collect();
            let mut px = vec![[0.02f32; 3]; w * h];
            for (i, p) in px.iter_mut().enumerate() {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                for (f, (_, _, skin)) in found.iter().zip(faces) {
                    let [x0, y0, x1, y1] = f.bbox;
                    if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                        *p = [*skin; 3];
                    }
                }
            }
            let main = crate::faces::main_boxes(&found, (w as f32, h as f32));
            spare_faces(2.0, &px, (w, h), None, &main)
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        // A subject in shade at 0.12, a bystander under a lamp: only one of nearly its size counts.
        assert_eq!(ev(&[(0.1, 0.12, 0.05), (0.5, 0.05, 0.3)]), 2.0);
        near(ev(&[(0.1, 0.12, 0.05), (0.5, 0.1, 0.3)]), 0.0);
        // Alone: nothing at 0.03, half at 0.045, all of it from 0.06 on.
        for (side, want) in [(0.0301, 2.0), (0.045, 1.0), (0.0601, 0.0), (0.2, 0.0)] {
            let got = ev(&[(0.5, side, 0.3)]);
            assert!((got - want).abs() < 0.02, "{side}: {got}");
        }
    }

    #[test]
    fn raster_strips_match_whole_image_conversion() {
        use image::{DynamicImage, ImageBuffer, Luma, Rgb, Rgba};
        // 150 rows: two full strips and a partial one. Rgb8 is what JPEG decodes to, Rgba8 is
        // PNG with alpha, Rgb16 is a 16-bit TIFF, Luma16 a 16-bit grey PNG.
        let (w, h) = (37u32, 150u32);
        let v = |x: u32, y: u32, k: u32| (x * 7 + y * 13 + k * 31) % 256;
        let imgs = [
            DynamicImage::ImageRgb8(ImageBuffer::from_fn(w, h, |x, y| {
                Rgb([0, 1, 2].map(|k| v(x, y, k) as u8))
            })),
            DynamicImage::ImageRgba8(ImageBuffer::from_fn(w, h, |x, y| {
                Rgba([0, 1, 2, 3].map(|k| v(x, y, k) as u8))
            })),
            DynamicImage::ImageRgb16(ImageBuffer::from_fn(w, h, |x, y| {
                Rgb([0, 1, 2].map(|k| (v(x, y, k) * 257 + x) as u16))
            })),
            DynamicImage::ImageLuma16(ImageBuffer::from_fn(w, h, |x, y| {
                Luma([(v(x, y, 0) * 251 + y) as u16])
            })),
        ];
        for img in imgs {
            let whole: Vec<[f32; 3]> = img
                .to_rgba32f()
                .as_raw()
                .chunks_exact(4)
                .map(|c| [c[0], c[1], c[2]].map(|x| srgb_decode(x * c[3])))
                .collect();
            let strips = raster_linear(&img);
            let same = whole.len() == strips.len()
                && whole
                    .iter()
                    .zip(&strips)
                    .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits));
            assert!(same, "{:?} differs", img.color());
        }
    }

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
        let g = wb_assist(&px, AutoWb::Full, None).unwrap();
        assert!(g[2] < g[1] && g[0] > g[1], "{g:?}");
        assert!(wb_assist(&px, AutoWb::Off, None).is_none());
        let a = wb_assist(&px, AutoWb::Assist, None).unwrap();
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

    /// A grey `w × h` frame whose columns left of `edge` are `lo` and the rest `hi`.
    fn step(w: usize, h: usize, edge: usize, lo: f32, hi: f32) -> Vec<[f32; 3]> {
        (0..w * h)
            .map(|i| [if i % w < edge { lo } else { hi }; 3])
            .collect()
    }

    /// S08-A59, how much: waves of 24 to 7 source pixels a cycle (8 to 2.3 of the small picture), shrunk to a third.
    /// The sharpening brings each closer to its own strength and none above it.
    #[test]
    fn sharpen_shrunk_gives_back_at_most_what_the_resize_took() {
        let (w, h) = (1200usize, 60usize);
        for period in [24.0f32, 15.0, 11.0, 9.0, 7.0] {
            let wave = |x: usize| 0.5 + 0.02 * (x as f32 * std::f32::consts::TAU / period).sin();
            let px = (0..w * h).map(|i| [wave(i % w); 3]).collect();
            let small = crate::geometry::resize(Frame32 { px, w, h }, 400);
            let mut sharp = small.clone();
            sharpen_shrunk(&mut sharp);
            // Strength against the source: the standard deviation of a row, its ends left out.
            let strength = |f: &Frame32| {
                let row: Vec<f64> = (20..f.w - 20)
                    .map(|x| f64::from(f.px[10 * f.w + x][1]))
                    .collect();
                let mean = row.iter().sum::<f64>() / row.len() as f64;
                let var = row.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / row.len() as f64;
                (2.0 * var).sqrt() / 0.02
            };
            let (a, b) = (strength(&small), strength(&sharp));
            eprintln!("S08-A59 period {period}: {a:.3} after the resize, {b:.3} sharpened");
            assert!(a < b && b <= 1.0, "period {period}: {a} -> {b}");
        }
    }

    #[test]
    fn sharpen_matches_an_independent_f64_loop() {
        let (w, h, amount, masking) = (32usize, 8usize, 0.8f64, 50.0f64);
        let mut px = step(w, h, 16, 0.2, 0.8);
        let plan = SharpenPlan {
            kernel: sharpen_kernel(1.0, 1.0).unwrap(),
            amount: amount as f32,
            threshold: (0.08 * masking / 100.0) as f32,
        };
        sharpen(&mut px, w, h, &plan);
        // σ = 1: k = 3, taps exp(−i²/2) normalised, clamped columns.
        let taps: Vec<f64> = (-3i64..=3)
            .map(|i| (-((i * i) as f64) / 2.0).exp())
            .collect();
        let sum: f64 = taps.iter().sum();
        let y = |x: i64| if x.clamp(0, 31) < 16 { 0.2f64 } else { 0.8 };
        let t = 0.08 * masking / 100.0;
        for x in [14usize, 15, 16, 17] {
            let blur: f64 = taps
                .iter()
                .enumerate()
                .map(|(j, wt)| wt / sum * y(x as i64 + j as i64 - 3))
                .sum();
            let d = y(x as i64) - blur;
            let u = ((d.abs() - t) / t).clamp(0.0, 1.0);
            let m = u * u * (3.0 - 2.0 * u);
            let want = (y(x as i64) + 1.5 * amount * m * d).clamp(0.0, 1.0);
            let got = f64::from(px[4 * w + x][0]);
            assert!((got - want).abs() < 1e-5, "x {x}: {got} vs {want}");
        }
    }

    #[test]
    fn nr_matches_an_independent_f64_loop() {
        let (w, h) = (40usize, 24usize);
        let mut seed = 7u32;
        let src: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let base = if i % w < 20 { 0.05 } else { 0.4 };
                [0.9f32, 1.0, 1.2].map(|k| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (base * k + (seed >> 8) as f32 / 16_777_216.0 * 0.04).max(0.0)
                })
            })
            .collect();
        let p = Params {
            nr_luma: 60.0,
            nr_color: 80.0,
            nr_detail: 30.0,
            ..Params::default()
        };
        let sigma = nr_sigma(&src, w, h);
        assert!(sigma.iter().all(|&s| s > 0.0), "{sigma:?}");
        let plan = nr_plan(&p, sigma, 1.0).unwrap();
        assert_eq!(plan.levels.len(), 5);
        let mut px = src.clone();
        nr_denoise(&mut px, w, h, &plan, false);
        // f64: 2D B3 sums with clamped coordinates, soft thresholds, unbiased inverse.
        let k = [1.0f64, 4.0, 6.0, 4.0, 1.0].map(|v| v / 16.0);
        let mut c: Vec<[f64; 3]> = src
            .iter()
            .map(|v| {
                let [r, g, b] = v.map(|x| f64::from(x).max(0.0).sqrt());
                [(r + g + b) / 3.0, (r - b) / 2.0, (2.0 * g - r - b) / 4.0]
            })
            .collect();
        let mut acc = vec![[0f64; 3]; w * h];
        for lv in &plan.levels {
            let st = lv.step as i64;
            let at = |x: i64, y: i64| {
                c[(y.clamp(0, h as i64 - 1) as usize) * w + x.clamp(0, w as i64 - 1) as usize]
            };
            let next: Vec<[f64; 3]> = (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as i64, (i / w) as i64);
                    let mut s = [0f64; 3];
                    for (j, kj) in k.iter().enumerate() {
                        for (ii, ki) in k.iter().enumerate() {
                            let v = at(x + (ii as i64 - 2) * st, y + (j as i64 - 2) * st);
                            for ch in 0..3 {
                                s[ch] += kj * ki * v[ch];
                            }
                        }
                    }
                    s
                })
                .collect();
            for i in 0..w * h {
                for ch in 0..3 {
                    let d = c[i][ch] - next[i][ch];
                    let t = f64::from(lv.t[ch]);
                    acc[i][ch] += d.signum() * (d.abs() - t).max(0.0);
                }
            }
            c = next;
        }
        let mut worst = 0f64;
        for i in 0..w * h {
            let [y, a, b] = [0, 1, 2].map(|ch| c[i][ch] + acc[i][ch]);
            let q = [
                y + a - 2.0 * b / 3.0,
                y + 4.0 * b / 3.0,
                y - a - 2.0 * b / 3.0,
            ];
            for ch in 0..3 {
                let want = q[ch].max(0.0).powi(2) + f64::from(plan.var[ch]);
                worst = worst.max((f64::from(px[i][ch]) - want).abs());
            }
        }
        assert!(worst < 1e-5, "worst {worst}");
        assert_ne!(px, src, "nr did nothing");
    }

    #[test]
    fn dehaze_keeps_a_uniform_image_and_removes_synthetic_haze() {
        // A uniform image is all airlight: J = I wherever t lands.
        let flat = vec![[0.32, 0.32, 0.32]; 64 * 48];
        let m = haze_map(&flat, 64, 48, None).unwrap();
        for c in &flat {
            let o = m.remove(*c, 0.4, 0.6, 1.0);
            assert!(o.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-5), "{o:?}");
        }
        // Texture J under haze that thickens towards the top (t from 0.05 to 1), A neutral.
        let (w, h) = (160usize, 120usize);
        let air = [0.62f32; 3];
        let j: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let k = ((x / 5 + y / 5) % 3) as f32;
                [0.02 + 0.06 * k, 0.03 + 0.05 * k, 0.04 + 0.04 * k]
            })
            .collect();
        let hazy: Vec<[f32; 3]> = j
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let t = 0.05 + 0.95 * (i / w) as f32 / (h - 1) as f32;
                [0, 1, 2].map(|k| c[k] * t + air[k] * (1.0 - t))
            })
            .collect();
        let m = haze_map(&hazy, w, h, None).unwrap();
        assert!(
            m.air.iter().zip(air).all(|(a, b)| (a - b).abs() < 0.05),
            "{:?}",
            m.air
        );
        let rms = |v: &[[f32; 3]]| {
            let s: f32 = v
                .iter()
                .zip(&j)
                .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>())
                .sum();
            (s / (3 * v.len()) as f32).sqrt()
        };
        let out: Vec<[f32; 3]> = hazy
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let (u, v) = (
                    ((i % w) as f32 + 0.5) / w as f32,
                    ((i / w) as f32 + 0.5) / h as f32,
                );
                m.remove(*c, u, v, 1.0)
            })
            .collect();
        let (before, after) = (rms(&hazy), rms(&out));
        assert!(after < 0.6 * before, "rms {before} -> {after}");
    }

    #[test]
    fn dehaze_keeps_a_blue_sky_blue() {
        // Top third: the brightest bluish region (sets A); middle: a less blue sky; bottom: dark ground.
        let (w, h) = (96usize, 72usize);
        let px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| match i / w {
                0..=23 => [0.70, 0.80, 0.95],
                24..=47 => [0.60, 0.72, 0.82],
                _ => [0.05 + 0.02 * ((i % w / 4) % 3) as f32, 0.06, 0.05],
            })
            .collect();
        let m = haze_map(&px, w, h, None).unwrap();
        for i in (24 * w..48 * w).step_by(w + 7) {
            let (u, v) = (
                ((i % w) as f32 + 0.5) / w as f32,
                ((i / w) as f32 + 0.5) / h as f32,
            );
            let o = m.remove(px[i], u, v, 1.0);
            assert!(o[2] >= o[1] && o[1] >= o[0], "{o:?}");
        }
    }

    #[test]
    fn nr_removed_share_and_levels() {
        assert_eq!(removed_share(0.0), 0.0);
        // E[min(|X|,τ)²] → 1 for a large τ; 0.0 at 0; τ = 1: 2Φ(1)−1 − 2φ(1) + 2(1−Φ(1)) ≈ 0.5161.
        assert!((removed_share(8.0) - 1.0).abs() < 1e-4);
        assert!(
            (removed_share(1.0) - 0.5161).abs() < 1e-4,
            "{}",
            removed_share(1.0)
        );
        assert_eq!(nr_reach(1.0), 62);
        assert_eq!(nr_reach(0.5), 30);
        assert_eq!(nr_reach(0.27), 14);
        assert_eq!(nr_reach(0.01), 0);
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

    #[test]
    fn subject_light_zero_is_byte_identical_and_signed_ev_affects_subject_only() {
        let (w, h) = (32usize, 32usize);
        let src: Vec<[f32; 3]> = (0..w * h).map(|_| [0.18, 0.14, 0.10]).collect();
        let mask: Vec<f32> = (0..w * h)
            .map(|i| if i % w < w / 2 { 1.0 } else { 0.0 })
            .collect();
        let p = Params::default();
        let mut a = src.clone();
        let mut b = src.clone();
        let fa = quantize8(&develop(&mut a, w, h, 0.0, &p, None, 0, None, 1.0));
        let fb = quantize8(&develop(
            &mut b,
            w,
            h,
            0.0,
            &p,
            None,
            0,
            Some((&mask, 0.0)),
            1.0,
        ));
        assert_eq!(
            fa.as_raw(),
            fb.as_raw(),
            "subject light 0 must be byte-identical"
        );

        let mut dark = src.clone();
        let mut bright = src.clone();
        let fd = develop(&mut dark, w, h, 0.0, &p, None, 0, Some((&mask, -0.8)), 1.0);
        let fl = develop(&mut bright, w, h, 0.0, &p, None, 0, Some((&mask, 0.8)), 1.0);
        let mut base = src;
        let f0 = develop(&mut base, w, h, 0.0, &p, None, 0, None, 1.0);
        // Inside mask (left): -0.8 darkens, +0.8 brightens.
        let inside = 16 * w + 4;
        assert!(luma(&fd.px[inside]) < luma(&f0.px[inside]) - 0.05);
        assert!(luma(&fl.px[inside]) > luma(&f0.px[inside]) + 0.05);
        // Outside mask (right): unchanged.
        let outside = 16 * w + 28;
        assert_eq!(fd.px[outside], f0.px[outside]);
        assert_eq!(fl.px[outside], f0.px[outside]);
    }

    #[test]
    fn clarity_edge_aware_default_unchanged_and_reduces_halos() {
        let (w, h) = (64usize, 64usize);
        // Sharp high-contrast step edge (dark left, bright right) to expose clarity halos.
        let src: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                if i % w < w / 2 {
                    [0.04, 0.04, 0.04]
                } else {
                    [0.45, 0.45, 0.45]
                }
            })
            .collect();
        let p_default = Params {
            clarity: 80.0,
            ..Default::default()
        };
        assert!(!p_default.clarity_edge_aware);
        let p_off = Params {
            clarity: 80.0,
            clarity_edge_aware: false,
            ..Default::default()
        };
        let p_on = Params {
            clarity: 80.0,
            clarity_edge_aware: true,
            ..Default::default()
        };
        let mut a = src.clone();
        let mut b = src.clone();
        let mut c = src.clone();
        let mut plain = src;
        let fa = quantize8(&develop(&mut a, w, h, 0.0, &p_default, None, 0, None, 1.0));
        let fb = quantize8(&develop(&mut b, w, h, 0.0, &p_off, None, 0, None, 1.0));
        assert_eq!(
            fa.as_raw(),
            fb.as_raw(),
            "default clarity_edge_aware must match box-blur output byte-for-byte"
        );
        let f_box = develop(&mut c, w, h, 0.0, &p_off, None, 0, None, 1.0);
        let mut c2 = plain.clone();
        let f_guided = develop(&mut c2, w, h, 0.0, &p_on, None, 0, None, 1.0);
        let f_none = develop(
            &mut plain,
            w,
            h,
            0.0,
            &Params::default(),
            None,
            0,
            None,
            1.0,
        );
        // Measure halo overshoot on the bright side right next to the edge (column 33).
        let at = 32 * w + 33;
        let halo_box = (luma(&f_box.px[at]) - luma(&f_none.px[at])).abs();
        let halo_guided = (luma(&f_guided.px[at]) - luma(&f_none.px[at])).abs();
        assert!(
            halo_guided < halo_box,
            "edge-aware clarity should reduce halo near step edge: guided={halo_guided}, box={halo_box}"
        );
    }
}
