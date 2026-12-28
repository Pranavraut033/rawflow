// SPDX-License-Identifier: GPL-3.0-or-later
//! S02 stage 1 (decode) and the non-RAW rules of §2 item 10. Test names start with the case id.
//! Real RAW checks live in `samples.rs` (they need `RAWFLOW_SAMPLES`).

mod common;

use common::raw_row;
use rawflow_core::edit;
use rawflow_core::edit::{AutoWb, Basic, EditDoc, Normalize, Op, Optics, WbPreset};
use rawflow_core::look::Params;
use rawflow_core::preset;
use rawflow_core::render::{self, Linear, Look, RenderError};
use std::path::{Path, PathBuf};

fn neutral() -> Look {
    let preset = preset::parse(
        r#"{"schema":2,"id":"neutral","name":"Neutral","version":"1.0.0","attribution":{"authors":[{"name":"rawflow"}]}}"#,
    )
    .unwrap();
    Look { preset, lut: None }
}

/// A document with `auto_wb = off` and one `basic` op.
fn doc(f: impl FnOnce(&mut Basic)) -> EditDoc {
    let mut b = Basic::default();
    f(&mut b);
    EditDoc {
        normalize: Some(Normalize {
            auto_wb: Some(AutoWb::Off),
            ..Default::default()
        }),
        ops: vec![Op::Basic(b)],
        ..Default::default()
    }
}

fn dir(tag: &str) -> PathBuf {
    common::tmp_dir(tag)
}

fn grey_png(d: &Path, v: u8) -> PathBuf {
    let p = d.join("grey.png");
    image::RgbImage::from_pixel(32, 32, image::Rgb([v; 3]))
        .save(&p)
        .unwrap();
    p
}

fn srgb(c: f32) -> f32 {
    render::srgb_encode(c.clamp(0.0, 1.0))
}

/// The golden chart (golden.rs) as an 8-bit sRGB image, red scaled by `red`.
fn chart_rgb(red: f32) -> image::RgbImage {
    const W: usize = 256;
    const H: usize = 128;
    let hsv = |h: f32, s: f32, v: f32| -> [f32; 3] {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let (r, g, b) = match (h / 60.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        [r + v - c, g + v - c, b + v - c]
    };
    image::RgbImage::from_fn(W as u32, H as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let t = x as f32 / (W - 1) as f32;
        let lin = match y {
            0..=31 => [0.18 * (t * 10.0 - 6.0).exp2(); 3],
            32..=63 => hsv((x / 16) as f32 * 22.5, 0.35, 0.3),
            64..=95 => hsv((x / 16) as f32 * 22.5, 0.85, 0.3),
            96..=111 => hsv(
                20.0 + (x / 32) as f32 * 3.0,
                0.3 + (x / 32) as f32 * 0.05,
                0.12 + (x / 32) as f32 * 0.06,
            ),
            _ => hsv((x / 32) as f32 * 45.0, 0.2, 1.2 + t * 1.8),
        };
        let q = |c: f32| (srgb(c) * 255.0 + 0.5) as u8;
        image::Rgb([q(lin[0] * red), q(lin[1]), q(lin[2])])
    })
}

/// A JPEG of `img` with an EXIF APP1 segment holding only the orientation tag.
fn jpeg_with_orientation(img: &image::RgbImage, orientation: Option<u8>) -> Vec<u8> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
        .encode_image(img)
        .unwrap();
    let Some(o) = orientation else { return jpeg };
    let mut exif = b"Exif\0\0".to_vec();
    exif.extend([b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1]);
    exif.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, o, 0, 0, 0, 0, 0, 0]);
    let mut out = jpeg.get(..2).unwrap().to_vec(); // SOI
    out.extend([0xFF, 0xE1]);
    out.extend(((exif.len() + 2) as u16).to_be_bytes());
    out.extend(exif);
    out.extend(jpeg.get(2..).unwrap());
    out
}

fn px_of(l: &Linear) -> [f32; 3] {
    l.px[0]
}

#[test]
fn s02_a8_png_decode() {
    let d = dir("a8");
    let l = render::decode(&grey_png(&d, 118)).unwrap();
    assert!(!l.raw && l.knots.is_none() && l.cam.is_none());
    for c in px_of(&l) {
        assert!((c - 0.18116).abs() < 1e-4, "{c}");
    }
    let p16 = d.join("w16.png");
    image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_pixel(4, 4, image::Rgb([65535; 3]))
        .save(&p16)
        .unwrap();
    let l = render::decode(&p16).unwrap();
    assert_eq!(px_of(&l), [1.0; 3]);
    let pa = d.join("alpha0.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 0]))
        .save(&pa)
        .unwrap();
    let l = render::decode(&pa).unwrap();
    assert_eq!(px_of(&l), [0.0; 3]);
}

#[test]
fn s02_a43_alpha_on_encoded_value() {
    let d = dir("a43");
    let p = d.join("a128.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 128]))
        .save(&p)
        .unwrap();
    let l = render::decode(&p).unwrap();
    for c in px_of(&l) {
        assert!((c - 0.2159).abs() < 1e-4, "{c}");
    }
}

#[test]
fn s02_a9_a17_grey_png_exports_as_itself() {
    let d = dir("a9");
    let p = grey_png(&d, 118);
    let q = |doc: &EditDoc| {
        let (f, _) = render::frame(&p, &neutral(), doc, 1).unwrap();
        render::quantize8(&f)
    };
    let img = q(&doc(|_| {}));
    assert!(
        img.pixels().all(|p| p.0 == [118; 3]),
        "{:?}",
        img.get_pixel(0, 0)
    );
    let img = q(&doc(|b| b.exposure_ev = Some(1.0)));
    assert!(
        img.pixels().all(|p| p.0 == [167; 3]),
        "{:?}",
        img.get_pixel(0, 0)
    );
}

#[test]
fn s02_a10_exif_orientation_of_a_jpeg() {
    let d = dir("a10");
    let img = image::RgbImage::from_fn(40, 24, |x, y| {
        image::Rgb([(x * 6) as u8, (y * 10) as u8, 128])
    });
    let export = |name: &str, o: Option<u8>| {
        let src = d.join(format!("{name}.jpg"));
        std::fs::write(&src, jpeg_with_orientation(&img, o)).unwrap();
        let out = d.join(format!("{name}-out.jpg"));
        let look = neutral();
        render::render(&src, &look, &doc(|_| {}), &out, None, 1).unwrap();
        image::open(&out).unwrap().to_rgb8()
    };
    let plain = export("plain", None);
    let six = export("six", Some(6));
    let two = export("two", Some(2));
    assert_eq!(plain.dimensions(), (40, 24));
    assert_eq!(six.dimensions(), (24, 40));
    assert_eq!(
        two.dimensions(),
        (40, 24),
        "orientation 2 does not turn the picture"
    );
    // Rotated as v1's rotate90 (the two JPEG round trips differ by a little only).
    let turned = image::imageops::rotate90(&plain);
    let sum: u64 = turned
        .as_raw()
        .iter()
        .zip(six.as_raw())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let mean = sum as f64 / turned.as_raw().len() as f64;
    assert!(mean < 3.0, "mean difference {mean}");
}

fn linear(raw: bool, knots: Option<Vec<f32>>, has_matrix: bool) -> Linear {
    Linear {
        px: vec![[0.18; 3]; 16 * 16],
        w: 16,
        h: 16,
        orientation: 1,
        raw,
        knots,
        cam: has_matrix.then(|| common::sony_cam([2.6, 1.0, 1.8])),
    }
}

#[test]
fn s02_a11_ignored_by_file_kind() {
    let d = dir("a11");
    let jpg = d.join("a.jpg");
    std::fs::write(
        &jpg,
        jpeg_with_orientation(&image::RgbImage::new(16, 16), None),
    )
    .unwrap();
    let (_, info) = render::frame(&jpg, &neutral(), &EditDoc::default(), 1).unwrap();
    assert_eq!(
        info.ignored,
        [
            "basic.wb_preset",
            "normalize.exposure_target_ev",
            "optics.distortion"
        ]
    );
    let look = neutral();
    let none = EditDoc::default();
    let (_, info) = render::frame_from_linear(linear(true, None, true), &look, &none, 1);
    assert_eq!(info.ignored, ["optics.distortion"]);
    let (_, info) =
        render::frame_from_linear(linear(true, Some(vec![0.0; 9]), true), &look, &none, 1);
    assert!(info.ignored.is_empty(), "{:?}", info.ignored);
    // A RAW without a colour matrix cannot honour `wb_preset`.
    let (_, info) =
        render::frame_from_linear(linear(true, Some(vec![0.0; 9]), false), &look, &none, 1);
    assert_eq!(info.ignored, ["basic.wb_preset"]);
}

fn small_jpeg(d: &Path, red: f32) -> PathBuf {
    let p = d.join(format!("chart-{red}.jpg"));
    std::fs::write(&p, jpeg_with_orientation(&chart_rgb(red), None)).unwrap();
    p
}

#[test]
fn s02_a12_wb_preset_ignored_on_a_jpeg() {
    let p = small_jpeg(&dir("a12"), 1.0);
    let look = neutral();
    let (a, _) =
        render::frame(&p, &look, &doc(|b| b.wb_preset = Some(WbPreset::AsShot)), 1).unwrap();
    let (b, info) = render::frame(
        &p,
        &look,
        &doc(|b| b.wb_preset = Some(WbPreset::Tungsten)),
        1,
    )
    .unwrap();
    assert_eq!(a.px, b.px);
    assert!(info.ignored.contains(&"basic.wb_preset"));
}

#[test]
fn s02_a13_auto_wb_applies_to_a_jpeg() {
    let p = small_jpeg(&dir("a13"), 1.2);
    let look = neutral();
    let with = |m: AutoWb| EditDoc {
        normalize: Some(Normalize {
            auto_wb: Some(m),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (full, info) = render::frame(&p, &look, &with(AutoWb::Full), 1).unwrap();
    let (off, _) = render::frame(&p, &look, &with(AutoWb::Off), 1).unwrap();
    assert_ne!(full.px, off.px);
    assert!(!info.ignored.contains(&"normalize.auto_wb"));
}

#[test]
fn s02_a14_pick_temp_tint_apply_to_a_jpeg() {
    let p = Params {
        wb_pick: [2.0, 1.0],
        ..Default::default()
    };
    let (one, two) = (
        render::wb_multipliers(&Params::default()),
        render::wb_multipliers(&p),
    );
    assert_eq!((two[0], two[1], two[2]), (one[0] * 2.0, one[1], one[2]));
    let path = small_jpeg(&dir("a14"), 1.0);
    let look = neutral();
    let (base, _) = render::frame(&path, &look, &doc(|_| {}), 1).unwrap();
    for set in [
        (|b: &mut Basic| b.temp = Some(50.0)) as fn(&mut Basic),
        |b| b.tint = Some(50.0),
        |b| b.wb_pick = Some([2.0, 1.0]),
    ] {
        let (f, _) = render::frame(&path, &look, &doc(set), 1).unwrap();
        assert_ne!(f.px, base.px);
    }
}

#[test]
fn s02_a15_a16_no_auto_exposure_and_no_target_on_a_jpeg() {
    let d = dir("a15");
    let p = d.join("dark.jpg");
    let v = (srgb(0.045) * 255.0 + 0.5) as u8;
    std::fs::write(
        &p,
        jpeg_with_orientation(
            &image::RgbImage::from_pixel(64, 64, image::Rgb([v; 3])),
            None,
        ),
    )
    .unwrap();
    let look = neutral();
    let (_, info) = render::frame(&p, &look, &doc(|_| {}), 1).unwrap();
    assert_eq!(info.auto_ev, 0.0);
    let target = |ev: f64| EditDoc {
        normalize: Some(Normalize {
            exposure_target_ev: Some(ev),
            auto_wb: Some(AutoWb::Off),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (a, _) = render::frame(&p, &look, &target(0.0), 1).unwrap();
    let (b, info) = render::frame(&p, &look, &target(1.0), 1).unwrap();
    assert_eq!(a.px, b.px);
    assert!(info.ignored.contains(&"normalize.exposure_target_ev"));
}

#[test]
fn s02_a18_highlight_desaturation_is_raw_only() {
    let v = [1.0, 0.8, 0.8];
    let on = render::highlight_desat(v, true);
    assert!(on.iter().all(|c| (c - 0.9).abs() < 1e-6), "{on:?}");
    assert_eq!(render::highlight_desat(v, false), v);
}

// ---------- highlights at decode (S02 §3.2a) ----------

/// White balances of three sample files, one with red below green, and none.
const WBS: [[f32; 3]; 5] = [
    [3.289, 1.0, 1.410],
    [2.672, 1.0, 1.859],
    [1.953, 1.0, 3.176],
    [0.8, 1.0, 2.4],
    [1.0, 1.0, 1.0],
];

/// What rawler's own white balance and calibration make of `raw` (v1's decode).
fn rawler_linear(raw: &rawler::RawImage) -> Vec<[f32; 3]> {
    use rawler::imgop::develop::{Intermediate, ProcessingStep as S, RawDevelop};
    let steps = [
        S::Rescale,
        S::Demosaic,
        S::CropActiveArea,
        S::WhiteBalance,
        S::Calibrate,
        S::CropDefault,
    ];
    match RawDevelop::new_with(&steps).develop_intermediate(raw) {
        Ok(Intermediate::ThreeColor(img)) => img.data,
        _ => panic!("not a three-colour image"),
    }
}

/// `scene` (white-balanced RGB) times 0..`top` in `n` steps, as a sensor that saturates at `sat` records it.
fn exposed(scene: [f32; 3], wb: [f32; 3], sat: f32, top: f32, n: usize) -> Vec<[f32; 3]> {
    (0..n)
        .map(|i| {
            let e = top * i as f32 / (n - 1) as f32;
            [0, 1, 2].map(|c| (scene[c] * e / wb[c]).min(sat))
        })
        .collect()
}

/// The pixels stage 2 goes on with: decoded, clamped, faded where the file still needs it.
fn scene_linear(raw: &rawler::RawImage) -> Vec<[f32; 3]> {
    let lin = render::linear_from_raw(raw).unwrap();
    let on = lin.fades();
    lin.px
        .iter()
        .map(|p| render::highlight_desat(p.map(|c| c.max(0.0)), on))
        .collect()
}

/// The most any pixel's green lies below both red and blue.
fn magenta(px: &[[f32; 3]]) -> f32 {
    px.iter().fold(0.0, |m, [r, g, b]| m.max(r.min(*b) - g))
}

/// The largest change of a channel from one pixel to the next.
fn jump(px: &[[f32; 3]]) -> f32 {
    px.windows(2)
        .flat_map(|w| [0, 1, 2].map(|c| (w[1][c] - w[0][c]).abs()))
        .fold(0.0, f32::max)
}

/// S02-A58: a white wall exposed from black to far past clipping stays neutral, never magenta, never darker and
/// without a jump, on the rebuilt path and on rawler's. So does a sensor that stops under its listed white level.
#[test]
fn s02_a58_ramp_through_clipping() {
    let n = 8001;
    for wb in WBS {
        for sat in [0.90, 0.93, 0.95, 0.99, 1.0, 1.069] {
            for d65 in [true, false] {
                if !d65 && sat < 0.98 {
                    continue; // rawler's own path is as v1 (S02 §3.2a)
                }
                if !d65 && wb[0] < 1.0 {
                    // rawler's soft clip itself jumps (0.03) when green does not clip first; no sample file does that.
                    continue;
                }
                let raw = raw_row(&exposed([1.0; 3], wb, sat, 4.0, n), wb, d65);
                let px = scene_linear(&raw);
                let (magenta, jump) = (magenta(&px), jump(&px));
                let mut tint = 0f32;
                for p in &px {
                    let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
                    tint = tint.max(hi - lo);
                }
                let what = format!("wb {wb:?} sat {sat} d65 {d65}");
                println!("S02-A58 {what}: tint {tint:.4} magenta {magenta:.4} jump {jump:.5}");
                assert!(magenta < 0.005, "{what}: magenta {magenta}");
                assert!(jump < 0.005, "{what}: jump {jump}"); // the scene itself rises 0.0005 a step
                if d65 {
                    assert!(tint < 0.005, "{what}: tint {tint}");
                    let down = px.windows(2).any(|w| w[1][1] < w[0][1] - 1e-5);
                    assert!(!down, "{what}: darker as the light rises");
                }
                let end = px[n - 1];
                assert!((end[0] - end[2]).abs() < 0.005, "{what}: blown is {end:?}");
            }
        }
    }
}

/// S02-A58, coloured light: no jump on the way to white, never magenta, and a pixel with a
/// channel left keeps its colour and its shading.
#[test]
fn s02_a58_only_blown_pixels_go_neutral() {
    let n = 8001;
    for wb in WBS {
        for scene in [
            [0.20, 0.45, 1.0], // evening sky
            [0.45, 0.70, 1.0], // sky
            [0.80, 0.90, 1.0], // pale sky
            [1.0, 0.70, 0.55], // skin
            [1.0, 0.55, 0.15], // lamp
        ] {
            let raw = raw_row(&exposed(scene, wb, 1.0, 8.0, n), wb, true);
            let px = scene_linear(&raw);
            let (magenta, jump) = (magenta(&px), jump(&px));
            println!("S02-A58 wb {wb:?} scene {scene:?}: jump {jump:.4} magenta {magenta:.4}");
            assert!(jump < 0.02, "wb {wb:?} scene {scene:?}: jump {jump}"); // the scene rises 0.001 a step
                                                                            // Red below green only at a white balance no sample has: red then clips first and 2 % is left.
            let limit = if wb[0] < 1.0 { 0.025 } else { 0.005 };
            assert!(
                magenta < limit,
                "wb {wb:?} scene {scene:?}: magenta {magenta}"
            );
        }
    }
    // Green and blue blown, red not (daylight cloud): red still draws the cloud.
    let wb = WBS[0];
    let at = |r: f32| render::rebuild_highlights([r, 1.0, 1.0], [0.0, 1.0, 1.0], wb);
    let (a, b) = (at(0.6), at(0.8));
    assert_eq!((a[0], b[0]), (0.6 * wb[0], 0.8 * wb[0]));
    assert!(b[1] > a[1] + 0.5 && b[2] > a[2] + 0.5, "{a:?} {b:?}");
    // One channel blown is not a blown pixel: the other two are untouched.
    let p = render::rebuild_highlights([1.0, 0.5, 0.2], [1.0, 0.0, 0.0], wb);
    assert_eq!(p, [wb[0], 0.5, 0.2 * wb[2]]);
}

/// S02-A59: below clipping the decode is rawler's bit for bit; a file without a D65 matrix is rawler's
/// everywhere and keeps the fade; missing white balance counts as 1.0.
#[test]
fn s02_a59_unclipped_and_fallback_decode_as_before() {
    let wb = WBS[1];
    let dark: Vec<[f32; 3]> = (0..4096u32)
        .map(|i| [i % 16, i / 16 % 16, i / 256].map(|c| c as f32 / 80.0))
        .collect();
    let raw = raw_row(&dark, wb, true);
    let lin = render::linear_from_raw(&raw).unwrap();
    assert!(lin.raw && lin.cam.is_some() && !lin.fades());
    // Colours outside sRGB keep their negative values, which `wb_preset` needs; stage 2 clamps them as rawler did.
    assert!(lin.px.iter().flatten().any(|&c| c < 0.0));
    let clamped: Vec<_> = lin.px.iter().map(|p| p.map(|c| c.max(0.0))).collect();
    assert_eq!(clamped, rawler_linear(&raw));

    let blown = exposed([1.0, 0.8, 0.6], wb, 1.0, 4.0, 4096);
    let raw = raw_row(&blown, wb, false);
    let lin = render::linear_from_raw(&raw).unwrap();
    assert!(lin.raw && lin.cam.is_none() && lin.fades());
    assert_eq!(lin.px, rawler_linear(&raw));

    let none = render::linear_from_raw(&raw_row(&dark, [f32::NAN; 3], true)).unwrap();
    let ones = render::linear_from_raw(&raw_row(&dark, [1.0; 3], true)).unwrap();
    assert_eq!(none.px, ones.px);
}

const WB_PRESETS: [(WbPreset, render::WbPreset, f32); 3] = [
    (WbPreset::Tungsten, render::WbPreset::Tungsten, 2850.0),
    (WbPreset::Daylight, render::WbPreset::Daylight, 5500.0),
    (WbPreset::Shade, render::WbPreset::Shade, 7500.0),
];

/// `raw` decoded with the preset's coefficients instead of the as-shot ones: how `wb_preset` worked before it moved
/// into the gain step.
fn decoded_at(raw: &rawler::RawImage, kelvin: f32) -> Linear {
    let mut raw = raw.clone();
    let m = render::linear_from_raw(&raw).unwrap().cam.unwrap().xyz2cam;
    raw.wb_coeffs = render::wb_preset_coeffs(Some(&m), kelvin).unwrap();
    render::linear_from_raw(&raw).unwrap()
}

/// S02-A62: on unclipped pixels, negative ones included, a preset gives what a decode with its coefficients gives:
/// the pixels, the automatic exposure and white balance, the grey point, and the finished frame, with dehaze too.
#[test]
fn s02_a62_wb_preset_equals_a_decode_at_it() {
    let wb = WBS[0];
    let cam: Vec<[f32; 3]> = (0..4096u32)
        .map(|i| [i % 16, i / 16 % 16, i / 256].map(|c| c as f32 / 80.0))
        .collect();
    let raw = raw_row(&cam, wb, true);
    let lin = render::linear_from_raw(&raw).unwrap();
    for (in_doc, preset, kelvin) in WB_PRESETS {
        let want = decoded_at(&raw, kelvin);
        let cam = render::CamWb::new(&lin, preset).unwrap();
        let mut worst = 0f32;
        for (a, b) in lin.px.iter().zip(&want.px) {
            for (x, y) in cam.apply(*a).iter().zip(b) {
                worst = worst.max((x - y.max(0.0)).abs());
            }
        }
        println!("S02-A62 {preset:?}: largest difference {worst:e}, linear");
        assert!(worst < 2e-6, "{preset:?}: {worst}");

        let at = |wb| EditDoc {
            normalize: Some(Normalize {
                auto_wb: Some(AutoWb::Full),
                ..Default::default()
            }),
            ops: vec![Op::Basic(Basic {
                wb_preset: Some(wb),
                highlights: Some(-60.0),
                ..Default::default()
            })],
            ..Default::default()
        };
        let look = neutral();
        let (a, ia) = render::frame_from_linear(lin.clone(), &look, &at(in_doc), 1);
        let (b, ib) = render::frame_from_linear(want.clone(), &look, &at(WbPreset::AsShot), 1);
        assert!((ia.auto_ev - ib.auto_ev).abs() < 1e-4, "{preset:?}");
        assert!(!ia.ignored.contains(&"basic.wb_preset"));
        let (a, b) = (render::quantize8(&a), render::quantize8(&b));
        let most = a.iter().zip(b.iter()).map(|(x, y)| x.abs_diff(*y)).max();
        assert!(most <= Some(1), "{preset:?}: {most:?}/255");

        // Dehaze is measured and removed at the preset's balance: its neutral airlight would be a cast at another. As
        // a square, because one row has no haze map.
        let hazy = |lin: &Linear, wb| {
            let square = Linear {
                w: 64,
                h: 64,
                ..lin.clone()
            };
            let mut d = at(wb);
            d.set("detail.dehaze", "100").unwrap();
            render::quantize8(&render::frame_from_linear(square, &look, &d, 1).0)
        };
        let (c, d) = (hazy(&lin, in_doc), hazy(&want, WbPreset::AsShot));
        let most = c.iter().zip(d.iter()).map(|(x, y)| x.abs_diff(*y)).max();
        println!("S02-A62 {preset:?}: dehaze off by {most:?}/255");
        assert!(most <= Some(1), "{preset:?}, dehaze: {most:?}/255");
        assert!(c.as_raw() != a.as_raw(), "{preset:?}: dehaze did nothing");

        let p = |wb_preset| Params {
            wb_preset,
            ..Default::default()
        };
        // Camera values 3, 12, 5 of 80: about grey, so the gains stay inside the picker's limits.
        let u = (3 + 16 * 12 + 256 * 5) as f32 / 4096.0;
        let a = render::pick_white(&lin, &p(preset), u, 0.5).unwrap();
        let b = render::pick_white(&want, &p(render::WbPreset::AsShot), u, 0.5).unwrap();
        let shot = render::pick_white(&lin, &p(render::WbPreset::AsShot), u, 0.5).unwrap();
        assert!((0..2).all(|i| (a[i] - b[i]).abs() < 1e-4), "{a:?} {b:?}");
        assert!((0..2).any(|i| (a[i] - shot[i]).abs() > 0.05), "{a:?}");
    }
}

/// S02-A62: through clipping under each preset, a wall that is white at that preset and coloured light: no jump, no
/// magenta, and the blown end is neutral, not the preset's tint.
#[test]
fn s02_a62_blown_pixels_stay_neutral_under_a_preset() {
    let n = 8001;
    for wb in WBS {
        for ((_, preset, kelvin), sat) in WB_PRESETS
            .into_iter()
            .flat_map(|p| [0.90, 0.95, 1.0].map(|s| (p, s)))
        {
            for scene in [[1.0; 3], [0.45, 0.70, 1.0], [1.0, 0.55, 0.15]] {
                // The same light on a sensor that stops at `sat`: as many steps clip in each channel.
                let raw = raw_row(&exposed(scene, wb, sat, 8.0 * sat, n), wb, true);
                let lin = render::linear_from_raw(&raw).unwrap();
                let cam = render::CamWb::new(&lin, preset).unwrap();
                let px: Vec<_> = lin.px.iter().map(|p| cam.apply(*p)).collect();
                let old: Vec<_> = decoded_at(&raw, kelvin)
                    .px
                    .iter()
                    .map(|p| p.map(|c| c.max(0.0)))
                    .collect();
                let (old_magenta, old_jump) = (magenta(&old), jump(&old));
                let (magenta, jump) = (magenta(&px), jump(&px));
                let most = px.iter().flatten().zip(old.iter().flatten());
                let most = most.fold(0f32, |m, (a, b)| m.max((a - b).abs()));
                let end = px[n - 1];
                let hi = end.iter().fold(0f32, |m, c| m.max(*c));
                let tint = end.iter().fold(0f32, |m, c| m.max((hi - c) / hi));
                let what = format!("wb {wb:?} {preset:?} sat {sat} scene {scene:?}");
                println!("S02-A62 {what}: jump {jump:.4} (decode {old_jump:.4}) magenta {magenta:.4} tint {tint:.4} off {most:.3}");
                assert!(px.iter().flatten().all(|c| c.is_finite() && *c >= 0.0));
                // How steeply a strong cast turns white is the preset's own: the ramp is the decode's at the two daylight
                // balances. At the others stage 1 may have lifted a clipped green (a blue sky as shot under lamps): the
                // way back is not exact there, and the pixel turns white a little earlier, over a shorter ramp.
                let exact = most < 0.01;
                assert!(exact || wb[0] < 2.0, "{what}: off {most}");
                let limit = if exact { old_jump + 0.001 } else { 0.1 };
                assert!(jump < limit, "{what}: jump {jump}");
                // Balances that no sample has make a scene that is itself magenta at a preset.
                let limit = 0.005f32.max(old_magenta + 0.001);
                assert!(magenta < limit, "{what}: magenta {magenta}");
                // The lamp's blue has not clipped yet at some of the as-shot balances: then it keeps its colour.
                if (0..3).all(|c| scene[c] * 8.0 / wb[c] >= 1.0) {
                    assert!(tint < 0.01, "{what}: blown is {end:?}");
                }
            }
        }
    }
}

/// S02-A62: as shot, and where a preset cannot be honoured, nothing changes: negative values are clamped as before.
#[test]
fn s02_a62_as_shot_and_unusable_presets() {
    let look = neutral();
    let run = |lin: &Linear, wb| {
        let (f, i) =
            render::frame_from_linear(lin.clone(), &look, &doc(|b| b.wb_preset = Some(wb)), 1);
        (f.px, i.ignored.contains(&"basic.wb_preset"))
    };
    let mut lin = linear(true, None, true);
    for (i, p) in lin.px.iter_mut().enumerate() {
        *p = [i as f32 / 256.0, 0.3, 0.1 - i as f32 / 512.0];
    }
    let mut clamped = lin.clone();
    for p in &mut clamped.px {
        *p = p.map(|c| c.max(0.0));
    }
    let shot = run(&lin, WbPreset::AsShot);
    assert_eq!(shot, run(&clamped, WbPreset::AsShot));
    assert!(!shot.1);
    let warm = run(&lin, WbPreset::Tungsten);
    assert!(warm.0 != shot.0 && !warm.1);
    // No matrix, one that cannot be inverted, no as-shot coefficients: ignored and named.
    let sony = common::sony_cam([2.6, 1.0, 1.8]);
    for cam in [
        None,
        Some(render::CamColor {
            xyz2cam: [[0.0; 3]; 3],
            ..sony
        }),
        Some(render::CamColor {
            wb: [0.0; 3],
            ..sony
        }),
        Some(render::CamColor {
            wb: [f32::INFINITY, 1.0, 1.8],
            ..sony
        }),
    ] {
        lin.cam = cam;
        let shot = run(&lin, WbPreset::AsShot).0;
        assert_eq!(run(&lin, WbPreset::Tungsten), (shot, true));
    }
    // Unusable coefficients in the file count as none: the photo is readable, and a preset gives it real ones.
    let px = vec![[0.2, 0.4, 0.3]; 256];
    let none = render::linear_from_raw(&raw_row(&px, [1.0; 3], true)).unwrap();
    for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        for c in 0..3 {
            let mut wb = [2.0, 1.0, 1.5];
            wb[c] = bad;
            let lin = render::linear_from_raw(&raw_row(&px, wb, true)).unwrap();
            assert_eq!(lin.px, none.px, "{wb:?}");
            assert!(!run(&lin, WbPreset::Daylight).1, "{wb:?}");
        }
    }
}

/// S02-A62: a hot pixel, or one the demosaic overshot, does not stand for the level where the sensor clips.
#[test]
fn s02_a62_an_outlier_does_not_move_the_clip_level() {
    let wb = [2.6, 1.0, 1.5];
    // Partly blown sky: green and blue at the level the sensor stops at, red below it.
    let mut px = vec![[0.7, 1.05, 1.05]; 120_000];
    let clean = render::linear_from_raw(&raw_row(&px, wb, true)).unwrap();
    px[777] = [1.3; 3];
    let spot = render::linear_from_raw(&raw_row(&px, wb, true)).unwrap();
    let top = clean.cam.unwrap().top;
    assert_eq!(top, spot.cam.unwrap().top);
    assert!(top.iter().all(|t| (1.05..1.0505).contains(t)), "{top:?}");
    for (_, preset, _) in WB_PRESETS {
        let at = |lin: &Linear| render::CamWb::new(lin, preset).unwrap().apply(lin.px[0]);
        assert_eq!(at(&clean), at(&spot), "{preset:?}");
    }
}

/// S02-A68: the level where a sensor stops is read from the file when that is under the listed white level, and a
/// bright surface that is not clipped is not taken for one.
#[test]
fn s02_a68_the_sensor_stops_below_the_white_level() {
    let wb = [2.4, 1.0, 1.6];
    let top = |px: &[[f32; 3]]| {
        let lin = render::linear_from_raw(&raw_row(px, wb, true)).unwrap();
        lin.cam.unwrap().top
    };
    for sat in [0.6, 0.90, 0.93, 0.95, 0.97] {
        // A white wall, dark to far past clipping, and a hot spot of the read-out above the level.
        let mut px = exposed([1.0; 3], wb, sat, 4.0, 200_001);
        px[5] = [1.1; 3];
        let t = top(&px);
        println!("S02-A68 sensor stops at {sat}: found {t:?}");
        assert!(t.iter().all(|t| (t - sat).abs() < 1e-3), "{sat}: {t:?}");
        // Red not clipped anywhere: it stops where the others do.
        let t = top(&exposed([0.2, 1.0, 1.0], wb, sat, 4.0, 200_001));
        assert!(t.iter().all(|t| (t - sat).abs() < 1e-3), "{sat}: {t:?}");
    }
    // From 0.98 on the white level itself is what counts as clipped.
    assert_eq!(top(&exposed([1.0; 3], wb, 0.985, 4.0, 8001)), [1.0; 3]);
    // An evenly lit surface at 0.90 of the white level, not clipped, with photon noise; and a gradient that ends there.
    let mut x = 1u32;
    let mut noise = || {
        let mut sum = 0.0;
        for _ in 0..12 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            sum += (x >> 8) as f32 / (1 << 24) as f32;
        }
        sum - 6.0
    };
    let mut surface = |cam: [f32; 3], sigma: f32| -> Vec<[f32; 3]> {
        (0..200_000)
            .map(|_| cam.map(|c| c * (1.0 + sigma * noise())))
            .collect()
    };
    for sigma in [0.01, 0.02] {
        let flat = surface([0.375, 0.90, 0.5625], sigma);
        assert_eq!(top(&flat), [1.0; 3], "noise {sigma}");
    }
    // With less noise nothing in the file tells it from a sensor that stops there, so the rebuild guards it. That moves
    // a neutral surface by its own noise at most, and a green or a blue one not at all.
    for (cam, most) in [
        ([0.375, 0.90, 0.5625], 0.04),
        ([0.20, 0.90, 0.30], 1e-5),
        ([0.15, 0.50, 0.90], 1e-5),
    ] {
        let mut raw = raw_row(&surface(cam, 0.005), wb, true);
        let lin = render::linear_from_raw(&raw).unwrap();
        // The same light far from the white level: nothing is rebuilt.
        raw.whitelevel.0 = vec![2; 3];
        let half = render::linear_from_raw(&raw).unwrap();
        assert!(lin.cam.unwrap().top[1] < 0.98 && half.cam.unwrap().top == [1.0; 3]);
        let off = lin
            .px
            .iter()
            .flatten()
            .zip(half.px.iter().flatten())
            .fold(0f32, |m, (a, b)| m.max((a - 2.0 * b).abs()));
        println!("S02-A68 even surface {cam:?}, noise 0.5 %: moved by {off:.4} at most");
        assert!(off <= most, "{cam:?}: {off}");
    }
    let ramp: Vec<[f32; 3]> = (0..200_000).map(|i| [i as f32 / 2.1e5; 3]).collect();
    assert_eq!(top(&ramp), [1.0; 3]);
}

#[test]
fn s02_a19_distortion_is_ignored_without_knots() {
    let p = small_jpeg(&dir("a19"), 1.0);
    let look = neutral();
    let with = |on: bool| EditDoc {
        ops: vec![Op::Optics(Optics {
            distortion: Some(on),
            ..Default::default()
        })],
        ..Default::default()
    };
    let (a, info) = render::frame(&p, &look, &with(true), 1).unwrap();
    let (b, _) = render::frame(&p, &look, &with(false), 1).unwrap();
    assert_eq!(a.px, b.px);
    assert!(info.ignored.contains(&"optics.distortion"));
    let (a, info) = render::frame_from_linear(linear(true, None, true), &look, &with(true), 1);
    let (b, _) = render::frame_from_linear(linear(true, None, true), &look, &with(false), 1);
    assert_eq!(a.px, b.px);
    assert!(info.ignored.contains(&"optics.distortion"));
}

#[test]
fn s02_a22_wb_gains_are_v1_bit_for_bit() {
    for temp in [-100.0f32, 0.0, 100.0] {
        for tint in [-100.0f32, 0.0, 100.0] {
            let p = Params {
                temp,
                tint,
                ..Default::default()
            };
            let want = render::wb_gains(temp, tint);
            let got = render::wb_multipliers(&p);
            assert_eq!(
                got.map(f32::to_bits),
                want.map(f32::to_bits),
                "{temp} {tint}"
            );
        }
    }
}

#[test]
fn s02_a36_bad_files_give_codes_and_change_nothing() {
    let d = dir("a36");
    let look = neutral();
    let mut jpeg = jpeg_with_orientation(&chart_rgb(1.0), None);
    // The `image` decoder fills in the missing part of a JPEG cut after its headers (measured: a cut
    // at 50% or 90% still decodes); a cut inside the headers is the damage it reports.
    jpeg.truncate(jpeg.len() / 10);
    let cases = [
        ("cut.jpg", jpeg, "E_DECODE_CORRUPT"),
        (
            "photo.heic",
            b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec(),
            "E_DECODE_UNSUPPORTED",
        ),
    ];
    for (name, bytes, code) in cases {
        let src = d.join(name);
        std::fs::write(&src, &bytes).unwrap();
        let before = blake3::hash(&bytes);
        let out = d.join("out.jpg");
        std::fs::write(&out, b"previous export").unwrap();
        let err = render::render(&src, &look, &EditDoc::default(), &out, None, 1).unwrap_err();
        let e = &err;
        assert_eq!(e.code(), code, "{name}: {e}");
        assert_eq!(std::fs::read(&out).unwrap(), b"previous export");
        assert!(!out.with_extension("jpg.tmp").exists());
        assert_eq!(blake3::hash(&std::fs::read(&src).unwrap()), before);
    }
}

#[test]
fn s02_a37_cct_to_xy() {
    let (x, y) = render::cct_to_xy(6500.0);
    assert!(
        (x - 0.313).abs() < 0.002 && (y - 0.324).abs() < 0.003,
        "{x} {y}"
    );
}

#[test]
fn s02_a38_wb_preset_coeffs() {
    assert_eq!(render::wb_preset_coeffs(None, 2850.0), None);
    let m = [
        [3.2404542, -1.5371385, -0.4985314],
        [-0.969_266, 1.8760108, 0.041556],
        [0.0556434, -0.2040259, 1.0572252],
    ];
    let c = render::wb_preset_coeffs(Some(&m), 6500.0).unwrap();
    assert!(c.iter().all(|v| v.is_finite() && *v > 0.0), "{c:?}");
    assert_eq!((c[1], c[3]), (1.0, 1.0));
}

#[test]
fn s02_a39_develop_ignores_wb_preset() {
    let one = |wb| {
        let p = Params {
            wb_preset: wb,
            ..Default::default()
        };
        let mut px: Vec<[f32; 3]> = (0..64).map(|i| [i as f32 / 64.0, 0.3, 0.2]).collect();
        render::quantize8(&render::develop(&mut px, 8, 8, 0.0, &p, None, 1, None, 1.0))
    };
    let a = one(render::WbPreset::AsShot);
    assert_eq!(a, one(render::WbPreset::Tungsten));
}

#[test]
fn s02_a42_panic_guard() {
    let r: Result<(), RenderError> = render::guard(|| panic!("a decoder gave up"));
    assert_eq!(r, Err(RenderError::DecodeUnsupported));
    assert_eq!(render::guard(|| Ok(3)), Ok(3));
}

#[test]
fn s02_a48_rawler_errors_map_to_codes() {
    use rawler::RawlerError;
    assert_eq!(
        render::raw_err(RawlerError::DecoderFailed("x".into())).code(),
        "E_DECODE_CORRUPT"
    );
    let he = "NEF compression NikonHE is not supported";
    assert_eq!(
        render::raw_err(RawlerError::DecoderFailed(he.into())).code(),
        "E_DECODE_UNSUPPORTED"
    );
    let unsupported = RawlerError::Unsupported {
        what: "x".into(),
        model: "m".into(),
        make: "k".into(),
        mode: "r".into(),
    };
    assert_eq!(render::raw_err(unsupported).code(), "E_DECODE_UNSUPPORTED");
    // A file that cannot be opened is an I/O error, not a damaged file.
    use std::os::unix::fs::PermissionsExt;
    let d = dir("a48");
    let p = d.join("locked.arw");
    std::fs::write(&p, b"not a raw").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&p).is_ok() {
        return; // running as root: the file is readable anyway
    }
    let e = render::decode(&p).unwrap_err();
    assert_eq!(e.code(), "E_RENDER_IO", "{e}");
}

#[test]
fn s02_a36_jpeg_cut_anywhere_is_corrupt() {
    let d = dir("a36cuts");
    let jpeg = jpeg_with_orientation(&chart_rgb(1.0), None);
    for cut in [
        jpeg.len() / 10,
        jpeg.len() / 2,
        jpeg.len() * 9 / 10,
        jpeg.len() - 20,
    ] {
        let p = d.join("cut.jpg");
        std::fs::write(&p, jpeg.get(..cut).unwrap()).unwrap();
        let e = render::decode(&p).unwrap_err();
        assert_eq!(
            e.code(),
            "E_DECODE_CORRUPT",
            "cut at {cut} of {}",
            jpeg.len()
        );
    }
    let p = d.join("whole.jpg");
    std::fs::write(&p, &jpeg).unwrap();
    assert!(render::decode(&p).is_ok());
    // Camera JPEGs (Sony) are zero-padded after the EOI marker, by up to ~32 KB.
    let mut padded = jpeg.clone();
    padded.resize(jpeg.len() + 31_424, 0);
    let p = d.join("padded.JPG");
    std::fs::write(&p, &padded).unwrap();
    assert!(render::decode(&p).is_ok());
}

#[test]
fn s02_a10_orientation_2_is_unchanged_and_6_turns() {
    let d = dir("a10b");
    let img = image::RgbImage::from_fn(40, 24, |x, y| {
        image::Rgb([(x * 6) as u8, (y * 10) as u8, 128])
    });
    let export = |name: &str, o: Option<u8>| {
        let src = d.join(format!("{name}.jpg"));
        std::fs::write(&src, jpeg_with_orientation(&img, o)).unwrap();
        let out = d.join(format!("{name}-out.jpg"));
        render::render(&src, &neutral(), &doc(|_| {}), &out, None, 1).unwrap();
        image::open(&out).unwrap().to_rgb8()
    };
    let (plain, two, six) = (
        export("p", None),
        export("t", Some(2)),
        export("s", Some(6)),
    );
    assert!(
        two.as_raw() == plain.as_raw(),
        "orientation 2 changed pixels"
    );
    // The whole frame is `rotate90` of the unrotated export, up to the two JPEG round trips.
    let turned = image::imageops::rotate90(&plain);
    assert_eq!(six.dimensions(), turned.dimensions());
    let max = turned
        .as_raw()
        .iter()
        .zip(six.as_raw())
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    println!("S02-A10 orientation 6 vs rotate90: max abs difference {max}");
    assert!(max <= 6, "max difference {max} (measured 3)");
}

#[test]
fn s02_a36_encoder_error_is_render_encode() {
    let e = render::encode_jpeg(&image::RgbImage::new(0, 0)).unwrap_err();
    assert_eq!(e, RenderError::Encode);
    assert_eq!(e.code(), "E_RENDER_ENCODE");
    // A size beyond 16 bit is an error, not a silently wrapped size.
    let wide = render::encode_jpeg(&image::RgbImage::new(65536, 1)).unwrap_err();
    assert_eq!(wide, RenderError::Encode);
    let tall = render::encode_jpeg(&image::RgbImage::new(1, 65536)).unwrap_err();
    assert_eq!(tall, RenderError::Encode);
}

/// W6: from `PIPELINE_VERSION` 4 the tables are on by default (nothing in this binary switches it).
#[test]
fn exact_math_is_off_by_default() {
    assert!(!render::exact_math());
}

/// Stage 5 applies the flips (S02 A33): they are not listed as ignored, and `frame` mirrors the frame.
#[test]
fn flips_are_applied_by_stage_5_and_not_ignored() {
    let look = neutral();
    let two_by_one = || Linear {
        px: vec![[0.1; 3], [0.5; 3]],
        w: 2,
        h: 1,
        orientation: 1,
        raw: false,
        knots: None,
        cam: None,
    };
    let with = |h: bool, v: bool| EditDoc {
        ops: vec![Op::Geometry(edit::Geometry {
            flip_h: Some(h),
            flip_v: Some(v),
            ..Default::default()
        })],
        ..Default::default()
    };
    let (plain, _) = render::frame_from_linear(two_by_one(), &look, &with(false, false), 1);
    let (flipped, info) = render::frame_from_linear(two_by_one(), &look, &with(true, true), 1);
    assert!(
        info.ignored.iter().all(|i| !i.starts_with("geometry.")),
        "{:?}",
        info.ignored
    );
    assert_eq!((flipped.w, flipped.h), (2, 1));
    assert_eq!(flipped.px, [plain.px[1], plain.px[0]]);
    assert_ne!(plain.px[0], plain.px[1]);
    assert_eq!((info.width, info.height), (2, 1));
}

#[test]
fn nonfinite_or_unordered_curves_are_the_identity() {
    let ramp: Vec<f32> = (0..1024).map(|i| i as f32 / 1023.0).collect();
    for pts in [
        vec![[0.0, 0.0], [f32::NAN, 0.5], [1.0, 1.0]],
        vec![[0.0, 0.0], [0.5, f32::INFINITY], [1.0, 1.0]],
        vec![[0.0, 0.0], [0.5, 0.2], [0.5, 0.4], [1.0, 1.0]],
        vec![[0.0, 0.0], [0.7, 0.2], [0.5, 0.4], [1.0, 1.0]],
    ] {
        assert_eq!(render::curve_table(&pts), ramp, "{pts:?}");
    }
}

#[test]
fn s02_a37_cct_hand_values() {
    for (k, x, y) in [
        (2850.0, 0.44752, 0.40764),
        (3800.0, 0.38980, 0.38237),
        (7500.0, 0.30036, 0.31031),
    ] {
        let (cx, cy) = render::cct_to_xy(k);
        assert!(
            (cx - x).abs() < 2e-5 && (cy - y).abs() < 2e-5,
            "{k}: {cx} {cy}"
        );
    }
}

#[test]
fn wb_pick_multiplier_by_hand() {
    // Patch (0.2, 0.1, 0.8): G/R = 0.5, G/B = 0.125 clamps to 0.25.
    let lin = Linear {
        px: vec![[0.2, 0.1, 0.8]; 100],
        w: 10,
        h: 10,
        orientation: 1,
        raw: false,
        knots: None,
        cam: None,
    };
    let [r, b] = render::pick_white(&lin, &Params::default(), 0.5, 0.5).unwrap();
    assert!((r - 0.5).abs() < 1e-4 && (b - 0.25).abs() < 1e-4, "{r} {b}");
    let m = render::wb_multipliers(&Params {
        wb_pick: [r, b],
        ..Default::default()
    });
    let g = render::wb_gains(0.0, 0.0);
    assert!((m[0] - g[0] * 0.5).abs() < 1e-4 && (m[2] - g[2] * 0.25).abs() < 1e-4 && m[1] == g[1]);
}
