// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage-5 geometry on the float frame (S02 §3.5, §3.9, §3.13; cases S02-A33, A40, A41).

use image::imageops::{self, FilterType};
use image::{DynamicImage, Rgb, RgbImage};
use rawflow_core::geometry::Geometry;
use rawflow_core::geometry::{
    apply, output_size, output_to_source, resize, view_to_source, Mapper,
};
use rawflow_core::lens::max_shift;
use rawflow_core::render::{quantize8, Frame32};

/// 2, 4, 5, 7 (mirrored EXIF values) and rotate 45 are no-ops, as in v1.
const ORIENTATIONS: [u16; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const ROTATES: [u32; 5] = [0, 45, 90, 180, 270];
const CROPS: [[f64; 4]; 3] = [
    [0.0, 0.0, 1.0, 1.0],
    [0.0, 0.5, 1.0, 0.5],
    [0.25, 0.0, 0.5, 1.0],
];

/// Pixel `(x, y)` carries its own position, so every move is visible in the values.
fn index_image(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| Rgb([x as u8, y as u8, 7]))
}

fn frame_of(img: &RgbImage) -> Frame32 {
    Frame32 {
        px: img
            .pixels()
            .map(|p| p.0.map(|c| c as f32 / 255.0))
            .collect(),
        w: img.width() as usize,
        h: img.height() as usize,
    }
}

/// v1's whole-pixel chain on 8 bits: orientation, rotate, flips, crop (render.rs 321–327, 863–883).
fn v1_chain(img: &RgbImage, orientation: u16, g: &Geometry) -> RgbImage {
    let mut img = match orientation {
        3 => imageops::rotate180(img),
        6 => imageops::rotate90(img),
        8 => imageops::rotate270(img),
        _ => img.clone(),
    };
    img = match g.rotate {
        90 => imageops::rotate90(&img),
        180 => imageops::rotate180(&img),
        270 => imageops::rotate270(&img),
        _ => img,
    };
    if g.flip_v {
        img = imageops::flip_vertical(&img);
    }
    if g.flip_h {
        img = imageops::flip_horizontal(&img);
    }
    let [x, y, w, h] = g.crop;
    let (iw, ih) = (img.width() as f64, img.height() as f64);
    let (cx, cy) = ((x * iw) as u32, (y * ih) as u32);
    let (cw, ch) = (
        ((w * iw) as u32).max(1).min(img.width() - cx),
        ((h * ih) as u32).max(1).min(img.height() - cy),
    );
    imageops::crop_imm(&img, cx, cy, cw, ch).to_image()
}

fn all_whole_pixel_geometries() -> Vec<(u16, Geometry)> {
    let mut v = Vec::new();
    for &o in &ORIENTATIONS {
        for &rotate in &ROTATES {
            for flips in 0..4 {
                for &crop in &CROPS {
                    v.push((
                        o,
                        Geometry {
                            rotate,
                            crop,
                            flip_h: flips & 1 != 0,
                            flip_v: flips & 2 != 0,
                            ..Geometry::default()
                        },
                    ));
                }
            }
        }
    }
    v
}

// ---- output_size, output_to_source -------------------------------------------------------------

#[test]
fn output_size_follows_orientation_rotate_and_crop() {
    let full = (6000, 4000);
    let g = Geometry::default();
    assert_eq!(output_size(&g, 1, full), full);
    assert_eq!(output_size(&g, 2, full), full);
    assert_eq!(output_size(&g, 6, full), (4000, 6000));
    let g90 = Geometry { rotate: 90, ..g };
    assert_eq!(output_size(&g90, 1, full), (4000, 6000));
    assert_eq!(output_size(&g90, 6, full), full);
    let crop = Geometry {
        crop: [0.25, 0.25, 0.5, 0.5],
        ..g
    };
    assert_eq!(output_size(&crop, 1, (100, 50)), (50, 25));
    // v1 truncation: x·w = 1.5 → 1, w·w = 1.5 → 1.
    let half = Geometry {
        crop: [0.5, 0.0, 0.5, 1.0],
        ..g
    };
    assert_eq!(output_size(&half, 1, (3, 2)), (1, 2));
    // cw is capped by what is left of the image and is at least 1.
    let edge = Geometry {
        crop: [0.9, 0.0, 0.5, 0.0],
        ..g
    };
    assert_eq!(output_size(&edge, 1, (10, 4)), (1, 1));
}

#[test]
fn output_size_straighten_uses_v1_rounding() {
    let g = Geometry {
        straighten: 5.0,
        ..Geometry::default()
    };
    let (w, h) = (100.0f32, 50.0f32);
    let (s, c) = 5.0f32.to_radians().sin_cos();
    let k = 1.0 / (c.abs() + s.abs() * w.max(h) / w.min(h));
    let expected = (((w * k) as usize).max(1), ((h * k) as usize).max(1));
    assert_eq!(output_size(&g, 1, (100, 50)), expected);
    // |a| ≤ 0.01 is not applied.
    let tiny = Geometry {
        straighten: 0.01,
        ..Geometry::default()
    };
    assert_eq!(output_size(&tiny, 1, (100, 50)), (100, 50));
    // A thin strip does not straighten to nothing.
    let strip = Geometry {
        straighten: 45.0,
        ..Geometry::default()
    };
    let (sw, sh) = output_size(&strip, 1, (100, 1));
    assert!(sw >= 1 && sh >= 1);
}

#[test]
fn output_to_source_identity_and_straighten_formula() {
    let g = Geometry::default();
    assert_eq!(output_to_source(3.0, 2.0, &g, 1, None, (10, 8)), (3.0, 2.0));
    // v1 formula (render.rs 897–898) by hand for 5° on 100×50.
    let g = Geometry {
        straighten: 5.0,
        ..Geometry::default()
    };
    let (ow, oh) = output_size(&g, 1, (100, 50));
    let (s, c) = 5.0f32.to_radians().sin_cos();
    let (x, y) = (10.0f32, 7.0f32);
    let (dx, dy) = (x - ow as f32 / 2.0, y - oh as f32 / 2.0);
    let expected = (c * dx - s * dy + 50.0, s * dx + c * dy + 25.0);
    assert_eq!(output_to_source(x, y, &g, 1, None, (100, 50)), expected);
}

#[test]
fn output_to_source_takes_each_pixel_where_the_v1_chain_does() {
    let img = index_image(5, 3);
    for (o, g) in all_whole_pixel_geometries() {
        let expected = v1_chain(&img, o, &g);
        assert_eq!(
            output_size(&g, o, (5, 3)),
            (expected.width() as usize, expected.height() as usize),
            "size, orientation {o}, {g:?}"
        );
        for (i, j, px) in expected.enumerate_pixels() {
            let (sx, sy) = output_to_source(i as f32, j as f32, &g, o, None, (5, 3));
            assert_eq!(
                px.0,
                [sx as u8, sy as u8, 7],
                "pixel ({i}, {j}), orientation {o}, {g:?}"
            );
            assert!(sx.fract() == 0.0 && sy.fract() == 0.0);
        }
    }
}

#[test]
fn output_to_source_applies_lens_last() {
    let g = Geometry::default();
    let k = [1.0f32, 1.05, 1.1];
    let full = (64, 48);
    // The centre of the frame does not move; a point off the centre does.
    let (cx, cy) = (31.5, 23.5);
    let (sx, sy) = output_to_source(cx, cy, &g, 1, Some(&k), full);
    assert!((sx - cx).abs() < 1e-4 && (sy - cy).abs() < 1e-4);
    let (sx, sy) = output_to_source(10.0, 5.0, &g, 1, Some(&k), full);
    assert!((sx - 10.0).abs() > 0.1 || (sy - 5.0).abs() > 0.1);
    // With rotate 90 the lens still acts on the decoded buffer: output (10, 5) is buffer (5, 37)
    // without the lens, and the lens moves it from there.
    let g90 = Geometry { rotate: 90, ..g };
    let plain = output_to_source(10.0, 5.0, &g90, 1, None, full);
    assert_eq!(plain, (5.0, 37.0));
    let lensed = output_to_source(10.0, 5.0, &g90, 1, Some(&k), full);
    assert!((lensed.0 - 5.0).abs() > 0.1 || (lensed.1 - 37.0).abs() > 0.1);
    // Flat knots change nothing.
    let flat = output_to_source(10.0, 5.0, &g, 1, Some(&[1.0, 1.0]), full);
    assert!((flat.0 - 10.0).abs() < 1e-4 && (flat.1 - 5.0).abs() < 1e-4);
}

// ---- view_to_source ------------------------------------------------------------------------------

fn close(a: (f32, f32), b: (f32, f32)) {
    assert!(
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
        "{a:?} vs {b:?}"
    );
}

#[test]
fn s02_a40_view_to_source_rotate_and_orientation() {
    let rot = Geometry {
        rotate: 90,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &rot, 1, 300, 200), (0.1, 0.75));
    close(
        view_to_source(0.25, 0.1, &Geometry::default(), 6, 300, 200),
        (0.1, 0.75),
    );
}

#[test]
fn s02_a41_view_to_source_flip_and_crop() {
    let flip = Geometry {
        flip_h: true,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &flip, 1, 300, 200), (0.75, 0.1));
    let both = Geometry {
        rotate: 90,
        flip_h: true,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &both, 1, 300, 200), (0.1, 0.25));
    let crop = Geometry {
        crop: [0.5, 0.0, 0.5, 1.0],
        ..Geometry::default()
    };
    close(view_to_source(0.5, 0.5, &crop, 1, 300, 200), (0.75, 0.5));
}

#[test]
fn view_to_source_other_turns_flip_v_and_straighten() {
    let g = Geometry {
        rotate: 180,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &g, 1, 300, 200), (0.75, 0.9));
    let g = Geometry {
        rotate: 270,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &g, 1, 300, 200), (0.9, 0.25));
    let g = Geometry {
        flip_v: true,
        ..Geometry::default()
    };
    close(view_to_source(0.25, 0.1, &g, 1, 300, 200), (0.25, 0.9));
    // The centre of the image is a fixed point of straighten.
    let g = Geometry {
        straighten: 5.0,
        ..Geometry::default()
    };
    close(view_to_source(0.5, 0.5, &g, 1, 300, 200), (0.5, 0.5));
    let (u, v) = view_to_source(0.9, 0.5, &g, 1, 300, 200);
    assert!(u < 0.9 && v > 0.5, "turned by 5°: ({u}, {v})");
}

#[test]
fn view_to_source_straighten_with_orientation_rotate_and_crop_follows_the_formula() {
    // Orientation 6 then rotate 90 on a 300×200 buffer leaves 300×200 for straighten.
    let (bw, bh) = (300usize, 200usize);
    let g = Geometry {
        straighten: 5.0,
        rotate: 90,
        crop: [0.1, 0.2, 0.6, 0.5],
        ..Geometry::default()
    };
    // §3.5 by hand, in f64.
    let expected = |u: f64, v: f64| {
        let (w, h) = (bw as f64, bh as f64);
        let (s, c) = 5.0f64.to_radians().sin_cos();
        let k = 1.0 / (c + s * w.max(h) / w.min(h));
        let (ow, oh) = ((w * k).floor(), (h * k).floor());
        let (u, v) = (0.1 + u * 0.6, 0.2 + v * 0.5);
        let (dx, dy) = ((u - 0.5) * ow, (v - 0.5) * oh);
        let (u, v) = ((c * dx - s * dy) / w + 0.5, (s * dx + c * dy) / h + 0.5);
        // rotate 90 inverted: (v, 1 − u); then orientation 6 the same.
        let (u, v) = (v, 1.0 - u);
        (v, 1.0 - u)
    };
    for (u, v) in [(0.3f32, 0.6f32), (0.9, 0.1), (0.0, 1.0)] {
        let (eu, ev) = expected(u as f64, v as f64);
        let got = view_to_source(u, v, &g, 6, bw, bh);
        assert!(
            (got.0 as f64 - eu).abs() < 1e-4 && (got.1 as f64 - ev).abs() < 1e-4,
            "({u}, {v}): {got:?} vs ({eu}, {ev})"
        );
    }
    // At a pixel centre the two functions agree within one pixel.
    let (ow, oh) = output_size(&g, 6, (bw, bh));
    for (i, j) in [(0, 0), (ow / 2, oh / 2), (ow - 1, oh - 1), (3, oh - 2)] {
        let (u, v) = ((i as f32 + 0.5) / ow as f32, (j as f32 + 0.5) / oh as f32);
        let (vu, vv) = view_to_source(u, v, &g, 6, bw, bh);
        let (ox, oy) = output_to_source(i as f32, j as f32, &g, 6, None, (bw, bh));
        assert!(
            (vu * bw as f32 - ox).abs() <= 1.0 && (vv * bh as f32 - oy).abs() <= 1.0,
            "({i}, {j}): view ({}, {}) vs output ({ox}, {oy})",
            vu * bw as f32,
            vv * bh as f32
        );
    }
}

// ---- apply ---------------------------------------------------------------------------------------

#[test]
fn identity_returns_the_frame_unmoved() {
    let img = index_image(4, 3);
    let f = frame_of(&img);
    let ptr = f.px.as_ptr();
    // Orientation 2 and rotate 45 are not moves, as in v1; straighten 0.01 is skipped.
    let g = Geometry {
        rotate: 45,
        straighten: 0.01,
        ..Geometry::default()
    };
    let out = apply(f, &g, 2, None);
    assert_eq!(out.px.as_ptr(), ptr);
    assert_eq!((out.w, out.h), (4, 3));
}

#[test]
fn s02_a33_unit_flip_h_swaps_a_2x1_frame() {
    let a = [0.1, 0.2, 0.3];
    let b = [0.7, 0.8, 0.9];
    let f = Frame32 {
        px: vec![a, b],
        w: 2,
        h: 1,
    };
    let g = Geometry {
        flip_h: true,
        ..Geometry::default()
    };
    let out = apply(f, &g, 1, None);
    assert_eq!((out.w, out.h), (2, 1));
    assert_eq!(out.px, vec![b, a]);
}

#[test]
fn s02_a33_unit_rotate_90_then_flip_h_equals_flip_h_of_rotate_90() {
    let f = frame_of(&index_image(3, 2));
    let rot = Geometry {
        rotate: 90,
        ..Geometry::default()
    };
    let flip = Geometry {
        flip_h: true,
        ..Geometry::default()
    };
    let both = Geometry {
        rotate: 90,
        flip_h: true,
        ..Geometry::default()
    };
    let stepwise = apply(apply(f.clone(), &rot, 1, None), &flip, 1, None);
    let at_once = apply(f, &both, 1, None);
    assert_eq!((at_once.w, at_once.h), (2, 3));
    assert_eq!(stepwise.px, at_once.px);
}

#[test]
fn s02_a33_unit_crop_with_flip_h_keeps_the_mirrored_right_half() {
    let f = frame_of(&index_image(4, 2));
    let g = Geometry {
        crop: [0.0, 0.0, 0.5, 1.0],
        flip_h: true,
        ..Geometry::default()
    };
    let out = apply(f.clone(), &g, 1, None);
    assert_eq!((out.w, out.h), (2, 2));
    for y in 0..2 {
        // Output (0, y), (1, y) are source columns 3 and 2.
        assert_eq!(out.px.get(y * 2).copied(), f.px.get(y * 4 + 3).copied());
        assert_eq!(out.px.get(y * 2 + 1).copied(), f.px.get(y * 4 + 2).copied());
    }
}

#[test]
fn whole_pixel_moves_equal_the_imageops_bytes_for_every_combination() {
    let img = index_image(3, 2);
    for (o, g) in all_whole_pixel_geometries() {
        let out = quantize8(&apply(frame_of(&img), &g, o, None));
        assert_eq!(out, v1_chain(&img, o, &g), "orientation {o}, {g:?}");
    }
}

fn smooth_frame(w: usize, h: usize) -> Frame32 {
    Frame32 {
        px: (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                [
                    (x * 0.031).sin() * 0.5 + 0.5,
                    (y * 0.047).cos() * 0.5 + 0.5,
                    ((x + y) * 0.013) % 1.0,
                ]
            })
            .collect(),
        w,
        h,
    }
}

fn bits(f: &Frame32) -> Vec<[u32; 3]> {
    f.px.iter().map(|p| p.map(f32::to_bits)).collect()
}

fn with_threads<T: Send>(n: usize, job: impl FnOnce() -> T + Send) -> T {
    rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .build()
        .unwrap()
        .install(job)
}

#[test]
fn apply_is_bit_equal_for_1_and_8_threads() {
    let g = Geometry {
        rotate: 90,
        straighten: 5.0,
        crop: [0.1, 0.1, 0.7, 0.8],
        flip_h: true,
        flip_v: false,
    };
    let knots = [1.0f32, 1.03, 1.08];
    let run = |n| with_threads(n, || apply(smooth_frame(97, 61), &g, 6, Some(&knots)));
    let (one, eight) = (run(1), run(8));
    assert_eq!((one.w, one.h), (eight.w, eight.h));
    assert_eq!(bits(&one), bits(&eight));
}

#[test]
fn straighten_matches_v1_apply_geometry_within_two_levels() {
    // A gradient pattern, so a wrong sign, a dropped crop origin or a wrong order shows.
    let img = RgbImage::from_fn(100, 60, |x, y| {
        Rgb([(x * 2) as u8, (y * 3) as u8, (x + y) as u8])
    });
    let cases = [
        Geometry {
            straighten: 5.0,
            ..Geometry::default()
        },
        Geometry {
            straighten: 5.0,
            rotate: 90,
            crop: [0.1, 0.2, 0.6, 0.5],
            ..Geometry::default()
        },
    ];
    for g in cases {
        let v1 = rawflow_core::render::apply_geometry(img.clone(), &(&g).into());
        let new = quantize8(&apply(frame_of(&img), &g, 1, None));
        assert_eq!(new.dimensions(), v1.dimensions(), "{g:?}");
        let worst = new
            .as_raw()
            .iter()
            .zip(v1.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(worst <= Some(2), "{g:?}: worst difference {worst:?}");
    }
}

// ---- resize --------------------------------------------------------------------------------------

fn v1_resize_size(w: u32, h: u32, max: u32) -> (usize, usize) {
    let r = DynamicImage::ImageRgb8(RgbImage::new(w, h)).resize(max, max, FilterType::Triangle);
    (r.width() as usize, r.height() as usize)
}

#[test]
fn resize_size_equals_v1_and_a_uniform_frame_stays_uniform() {
    // 6000×3999: 1364.97 rounds to 1365 (a floor would give 1364).
    for (w, h) in [(6000usize, 4000usize), (4000, 6000), (6000, 3999)] {
        let f = Frame32 {
            px: vec![[0.37, 0.5, 0.91]; w * h],
            w,
            h,
        };
        let out = resize(f, 2048);
        assert_eq!(
            (out.w, out.h),
            v1_resize_size(w as u32, h as u32, 2048),
            "{w}x{h}"
        );
        assert_eq!(out.px.len(), out.w * out.h);
        for p in &out.px {
            assert!(
                (p[0] - 0.37).abs() < 1e-5
                    && (p[1] - 0.5).abs() < 1e-5
                    && (p[2] - 0.91).abs() < 1e-5
            );
        }
    }
}

#[test]
fn resize_leaves_a_small_frame_alone_and_is_thread_independent() {
    let f = smooth_frame(50, 30);
    let ptr = f.px.as_ptr();
    let same = resize(f, 50);
    assert_eq!(same.px.as_ptr(), ptr);
    let big = smooth_frame(300, 200);
    let one = with_threads(1, || resize(big.clone(), 64));
    let eight = with_threads(8, || resize(big, 64));
    assert_eq!((one.w, one.h), (64, 43));
    assert_eq!(bits(&one), bits(&eight));
}

#[test]
fn resize_matches_image_triangle_on_a_float_frame() {
    let f = smooth_frame(300, 200);
    let flat: Vec<f32> = f.px.iter().flatten().copied().collect();
    let img = image::Rgb32FImage::from_raw(300, 200, flat).unwrap();
    let want = DynamicImage::ImageRgb32F(img)
        .resize(64, 64, FilterType::Triangle)
        .into_rgb32f();
    let got = resize(f, 64);
    assert_eq!((got.w as u32, got.h as u32), want.dimensions());
    let worst = got
        .px
        .iter()
        .flatten()
        .zip(want.as_raw())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 1e-6, "worst difference {worst}");
}

#[test]
fn lens_with_degenerate_input_gives_no_nan() {
    let g = Geometry::default();
    // A 1×1 frame has no radius; all-zero knots have no zoom: both mean "no lens".
    for (k, full) in [(&[1.0f32, 1.05][..], (1, 1)), (&[0.0, 0.0][..], (8, 6))] {
        let (x, y) = output_to_source(0.0, 0.0, &g, 1, Some(k), full);
        assert_eq!((x, y), (0.0, 0.0), "{k:?} {full:?}");
        assert_eq!(max_shift(Some(k), full.0, full.1), 0.0);
        let out = apply(smooth_frame(full.0, full.1), &g, 1, Some(k));
        assert!(out.px.iter().flatten().all(|c| c.is_finite()));
    }
}

#[test]
fn mapper_gives_the_same_positions_as_output_to_source() {
    let g = Geometry {
        rotate: 270,
        straighten: 3.0,
        flip_v: true,
        ..Geometry::default()
    };
    let k = [1.0f32, 1.02, 1.06];
    let m = Mapper::new(&g, 8, Some(&k), (64, 48));
    for (x, y) in [(0.0, 0.0), (7.0, 9.0), (20.5, 3.25)] {
        assert_eq!(
            m.map(x, y),
            output_to_source(x, y, &g, 8, Some(&k), (64, 48))
        );
    }
}

// ---- lens::max_shift -----------------------------------------------------------------------------

#[test]
fn max_shift_is_zero_without_knots() {
    assert_eq!(max_shift(None, 6000, 4000), 0.0);
    assert_eq!(max_shift(Some(&[]), 6000, 4000), 0.0);
    assert_eq!(max_shift(Some(&[1.0]), 6000, 4000), 0.0);
    assert_eq!(max_shift(Some(&[1.0, 1.0]), 6000, 4000), 0.0);
}

#[test]
fn max_shift_equals_the_largest_displacement_over_a_grid() {
    let full = (64usize, 48usize);
    let g = Geometry::default();
    for k in [
        &[1.0f32, 0.9, 0.8][..],
        &[1.0, 1.05, 1.1],
        &[1.0, 1.04, 0.97, 1.02, 1.0],
    ] {
        let mut grid = 0.0f32;
        for y in 0..full.1 {
            for x in 0..full.0 {
                let (sx, sy) = output_to_source(x as f32, y as f32, &g, 1, Some(k), full);
                grid = grid.max((sx - x as f32).hypot(sy - y as f32));
            }
        }
        let ms = max_shift(Some(k), full.0, full.1);
        assert!(grid > 0.5, "{k:?}: the knots move pixels");
        assert!(
            (ms - grid).abs() < 0.02 && ms >= grid - 1e-3,
            "{k:?}: max_shift {ms} vs grid {grid}"
        );
    }
}
