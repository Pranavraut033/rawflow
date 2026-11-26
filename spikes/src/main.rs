// SPDX-License-Identifier: GPL-3.0-or-later
//! P0 spikes S1–S3: rawler decode on real ARWs.
//! Usage: rawflow-spikes <dir-with-ARWs> <out-dir>
//! Prints one line of measurements per file; writes <out>/<name>.dev.jpg (rawler develop, sRGB)
//! and <out>/<name>.preview.jpg (embedded JPEG) for side-by-side colour sanity checks.

use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use std::path::Path;
use std::time::Instant;

fn ms(t: Instant) -> u128 {
    t.elapsed().as_millis()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (dir, out) = (Path::new(&args[1]), Path::new(&args[2]));
    std::fs::create_dir_all(out).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    files.sort();
    let params = RawDecodeParams::default();
    // Linear = rawler's develop minus the final sRGB gamma step.
    let linear = RawDevelop::new_with(&[
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::CropActiveArea,
        ProcessingStep::WhiteBalance,
        ProcessingStep::Calibrate,
        ProcessingStep::CropDefault,
    ]);
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let t = Instant::now();
        let src = RawSource::new(&f).unwrap();
        let dec = rawler::get_decoder(&src).unwrap();
        let raw = dec.raw_image(&src, &params, false).unwrap();
        let t_raw = ms(t);

        let t = Instant::now();
        let prev = dec.preview_image(&src, &params).unwrap();
        let t_prev = ms(t);
        let prev_dim = prev.as_ref().map(|p| (p.width(), p.height()));
        if let Some(p) = &prev {
            p.to_rgb8()
                .save(out.join(format!("{name}.preview.jpg")))
                .unwrap();
        }
        let t = Instant::now();
        let thumb = dec.thumbnail_image(&src, &params).unwrap();
        let t_thumb = ms(t);
        let thumb_dim = thumb.as_ref().map(|p| (p.width(), p.height()));

        let t = Instant::now();
        let img = linear.develop_intermediate(&raw).unwrap();
        let t_dev = ms(t);
        let Intermediate::ThreeColor(px) = &img else {
            panic!("not 3-colour")
        };
        let mut lum: Vec<f32> = px
            .data
            .iter()
            .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
            .collect();
        let clipped = px
            .data
            .iter()
            .filter(|p| p.iter().any(|&c| c >= 0.999))
            .count() as f64
            / px.data.len() as f64;
        let maxc = px
            .data
            .iter()
            .flat_map(|p| p.iter())
            .fold(0f32, |a, &b| a.max(b));
        let minc = px
            .data
            .iter()
            .flat_map(|p| p.iter())
            .fold(0f32, |a, &b| a.min(b));
        lum.sort_by(|a, b| a.total_cmp(b));
        let p50 = lum[lum.len() / 2];
        let dim = img.dim();

        let t = Instant::now();
        let mut srgb = img.clone();
        if let Intermediate::ThreeColor(p) = &mut srgb {
            p.for_each(|v: [f32; 3]| {
                v.map(|c| {
                    if c <= 0.0031308 {
                        12.92 * c.max(0.0)
                    } else {
                        1.055 * c.min(1.0).powf(1.0 / 2.4) - 0.055
                    }
                })
            });
        }
        srgb.to_dynamic_image()
            .unwrap()
            .to_rgb8()
            .save(out.join(format!("{name}.dev.jpg")))
            .unwrap();
        let t_save = ms(t);

        println!(
            "{name}: raw {}x{} cpp={} wb={:?} black={:?} white={:?} crop={:?} orient={:?} | decode_ms={t_raw} | preview={prev_dim:?} {t_prev}ms thumb={thumb_dim:?} {t_thumb}ms | develop_linear {}x{} {t_dev}ms min={minc:.3} max={maxc:.3} clipped={:.4}% p50_lum={p50:.4} | srgb_jpeg_ms={t_save} | rss_mb={}",
            raw.width, raw.height, raw.cpp, raw.wb_coeffs, raw.blacklevel, raw.whitelevel, raw.crop_area, raw.orientation,
            dim.w, dim.h, clipped * 100.0, rss_mb()
        );
    }
}

fn rss_mb() -> i64 {
    // Peak RSS (macOS reports bytes).
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
    ru.ru_maxrss / (1024 * 1024)
}
