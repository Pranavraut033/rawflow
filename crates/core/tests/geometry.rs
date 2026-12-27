// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage-5 geometry on the float frame (S02 §3.5, §3.9, §3.13; cases S02-A33, A40, A41).

use image::imageops::{self, FilterType};
use image::{DynamicImage, Rgb, RgbImage};
use rawflow_core::geometry::Geometry;
use rawflow_core::geometry::{
    apply, crop_space, output_size, output_to_source, resize, view_to_source, Mapper,
};
use rawflow_core::lens::max_shift;
use rawflow_core::render::{quantize8, srgb_encode, Frame32};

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

/// Hard black and white cells plus noise, with values outside 0..1.
fn rough_frame(w: usize, h: usize) -> Frame32 {
    let mut s = 7u32;
    let mut px = Vec::with_capacity(w * h);
    for i in 0..w * h {
        let cell = ((i % w / 3 + i / w / 3) % 2) as f32;
        px.push([0; 3].map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            cell + ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.4
        }));
    }
    Frame32 { px, w, h }
}

/// S02-A64, whole-pixel moves: every turn, flip and crop only copies values, bit for bit, on a frame where a
/// weight on any other pixel would show.
#[test]
fn s02_a64_whole_pixel_moves_copy_the_values() {
    let f = rough_frame(23, 17);
    for (o, g) in all_whole_pixel_geometries() {
        let out = apply(f.clone(), &g, o, None);
        let m = Mapper::new(&g, o, None, (f.w, f.h));
        for (i, p) in out.px.iter().enumerate() {
            let (x, y) = m.map((i % out.w) as f32, (i / out.w) as f32);
            assert_eq!((x.fract(), y.fract()), (0.0, 0.0));
            let want = f.px[y as usize * f.w + x as usize];
            assert_eq!(p.map(f32::to_bits), want.map(f32::to_bits), "{o} {g:?}");
        }
    }
}

/// S02-A64, no halo: with straighten, perspective and a lens every value lies within the four source pixels around
/// its position (indices clamped to the frame).
#[test]
fn s02_a64_no_value_leaves_the_four_pixels_around_it() {
    let f = rough_frame(61, 47);
    let knots = [1.0f32, 1.03, 1.08];
    let g = |straighten, vertical, horizontal| Geometry {
        straighten,
        vertical,
        horizontal,
        ..Geometry::default()
    };
    let cases = [
        (g(4.0, 0.0, 0.0), None),
        (g(0.0, 35.0, -20.0), None),
        (g(0.0, 0.0, 0.0), Some(&knots[..])),
        (g(-3.0, 15.0, 10.0), Some(&knots[..])),
    ];
    for (g, k) in cases {
        let out = apply(f.clone(), &g, 1, k);
        let m = Mapper::new(&g, 1, k, (f.w, f.h));
        for (i, p) in out.px.iter().enumerate() {
            let (x, y) = m.map((i % out.w) as f32, (i / out.w) as f32);
            let at = |dx: i64, dy: i64| {
                let xx = (x.floor() as i64 + dx).clamp(0, f.w as i64 - 1) as usize;
                let yy = (y.floor() as i64 + dy).clamp(0, f.h as i64 - 1) as usize;
                f.px[yy * f.w + xx]
            };
            let near = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            for (c, v) in p.iter().enumerate() {
                let lo = near.iter().map(|n| n[c]).fold(f32::MAX, f32::min);
                let hi = near.iter().map(|n| n[c]).fold(f32::MIN, f32::max);
                assert!(
                    (lo..=hi).contains(v),
                    "{g:?} pixel {i}: {v} not in {lo}..={hi}"
                );
            }
        }
    }
}

/// S02-A64, sharper: a fine diagonal wave, straightened, stays closer to the true wave than bilinear leaves it.
#[test]
fn s02_a64_fine_detail_survives_a_straighten() {
    let (w, h) = (160usize, 120usize);
    let wave = |x: f32, y: f32| 0.5 + 0.4 * (x * 1.1 + y * 0.6).sin();
    let f = Frame32 {
        px: (0..w * h)
            .map(|i| [wave((i % w) as f32, (i / w) as f32); 3])
            .collect(),
        w,
        h,
    };
    let g = Geometry {
        straighten: 3.0,
        ..Geometry::default()
    };
    let out = apply(f.clone(), &g, 1, None);
    let m = Mapper::new(&g, 1, None, (w, h));
    let (mut new, mut old) = (0f64, 0f64);
    for (i, p) in out.px.iter().enumerate() {
        let (x, y) = m.map((i % out.w) as f32, (i / out.w) as f32);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |dx: usize, dy: usize| {
            f.px[(y0 as usize + dy).min(h - 1) * w + (x0 as usize + dx).min(w - 1)][0]
        };
        let bilinear = (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy)
            + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy;
        new += f64::from(p[0] - wave(x, y)).powi(2);
        old += f64::from(bilinear - wave(x, y)).powi(2);
    }
    let n = out.px.len() as f64;
    let (new, old) = ((new / n).sqrt(), (old / n).sqrt());
    eprintln!("S02-A64 error against the true wave: Catmull-Rom {new:.4}, bilinear {old:.4}");
    assert!(new < 0.6 * old, "{new} against {old}");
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
        ..Geometry::default()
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

/// The sRGB curve backwards (IEC 61966-2-1).
fn decode(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// S02-A65: the shrink averages light. A black and white pattern finer than the small picture becomes the grey
/// that lets through half the light (0.735 encoded, not 0.5), and values above 1 count as white.
#[test]
fn s02_a65_a_fine_pattern_shrinks_to_its_mean_light() {
    for white in [1.0f32, 1.8] {
        let (w, h) = (400usize, 300usize);
        let f = Frame32 {
            px: (0..w * h)
                .map(|i| [((i % w + i / w) % 2) as f32 * white; 3])
                .collect(),
            w,
            h,
        };
        let out = resize(f, 50);
        let want = srgb_encode(0.5);
        for v in out.px.iter().flatten() {
            assert!((v - want).abs() < 0.01, "{v} against {want}");
        }
    }
}

/// S02-A65: apart from the light it is `image`'s Triangle filter.
#[test]
fn resize_matches_image_triangle_in_linear_light() {
    let f = smooth_frame(300, 200);
    let flat: Vec<f32> = f.px.iter().flatten().map(|v| decode(*v)).collect();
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
        .map(|(a, b)| (a - srgb_encode(*b)).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 2e-6, "worst difference {worst}");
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

// ---- uncropped canvas (S02-A56, S02-A57) ---------------------------------------------------------

/// The kept size `(iw, ih)` and the bounding canvas `(BW, BH)` by the S02 §3.9 formula, written out.
fn canvas(
    g: &Geometry,
    orientation: u16,
    full: (usize, usize),
) -> ((usize, usize), (usize, usize)) {
    let flipped =
        |(w, h): (usize, usize), turn: u32| if turn % 180 == 90 { (h, w) } else { (w, h) };
    let o = match orientation {
        3 => 180,
        6 => 90,
        8 => 270,
        _ => 0,
    };
    let (rw, rh) = flipped(flipped(full, o), g.rotate);
    let kept = Geometry {
        crop: [0.0, 0.0, 1.0, 1.0],
        ..*g
    };
    let (iw, ih) = output_size(&kept, orientation, full);
    if g.straighten.abs() <= 0.01 {
        return ((iw, ih), (rw, rh));
    }
    let (s, c) = (g.straighten as f32).to_radians().sin_cos();
    let (bw, bh) = (
        (rw as f32 * c.abs() + rh as f32 * s.abs()).ceil() as usize,
        (rw as f32 * s.abs() + rh as f32 * c.abs()).ceil() as usize,
    );
    let even = |b: usize, i: usize| i + 2 * (b - i).div_ceil(2);
    ((iw, ih), (even(bw, iw), even(bh, ih)))
}

#[test]
fn s02_a56_uncropped_canvas() {
    for (w, h) in [(60usize, 40usize), (61, 41), (60, 41), (61, 40)] {
        for (straighten, rotate, flip_h, flip_v, orientation) in [
            (5.0, 0, false, false, 1u16),
            (-30.0, 0, false, false, 1),
            (5.0, 90, true, false, 1),
            (-30.0, 90, true, false, 6),
            (0.0, 0, false, false, 1),
            (0.0, 270, true, false, 8),
            (5.0, 180, false, true, 1),
            (-30.0, 180, true, true, 3),
        ] {
            let kept = Geometry {
                straighten,
                rotate,
                flip_h,
                flip_v,
                ..Geometry::default()
            };
            // The crop is ignored in the uncropped mode.
            let un = Geometry {
                crop: [0.2, 0.3, 0.5, 0.4],
                uncropped: true,
                ..kept
            };
            let ((iw, ih), (bw, bh)) = canvas(&kept, orientation, (w, h));
            let tag = format!(
                "{w}x{h} {straighten}° rotate {rotate} flip {flip_h} {flip_v} o {orientation}"
            );
            assert_eq!(output_size(&un, orientation, (w, h)), (bw, bh), "{tag}");
            assert!(
                bw >= iw && bh >= ih && (bw - iw) % 2 == 0 && (bh - ih) % 2 == 0,
                "{tag}"
            );
            let (dx, dy) = ((bw - iw) / 2, (bh - ih) / 2);
            let (mk, mu) = (
                Mapper::new(&kept, orientation, None, (w, h)),
                Mapper::new(&un, orientation, None, (w, h)),
            );
            for j in 0..ih {
                for i in 0..iw {
                    let a = mk.map(i as f32, j as f32);
                    let b = mu.map((i + dx) as f32, (j + dy) as f32);
                    assert_eq!(
                        (a.0.to_bits(), a.1.to_bits()),
                        (b.0.to_bits(), b.1.to_bits()),
                        "{tag}: ({i}, {j})"
                    );
                    assert!(
                        mu.map_inside((i + dx) as f32, (j + dy) as f32).1,
                        "{tag}: ({i}, {j}) inside"
                    );
                }
            }
            let fa = apply(
                frame_of(&index_image(w as u32, h as u32)),
                &kept,
                orientation,
                None,
            );
            let fb = apply(
                frame_of(&index_image(w as u32, h as u32)),
                &un,
                orientation,
                None,
            );
            assert_eq!((fa.w, fa.h, fb.w, fb.h), (iw, ih, bw, bh), "{tag}");
            for j in 0..ih {
                for i in 0..iw {
                    assert_eq!(
                        fa.px[j * iw + i],
                        fb.px[(j + dy) * bw + i + dx],
                        "{tag}: ({i}, {j})"
                    );
                }
            }
        }
    }
    // Inside test: the canvas corners lie off a turned picture, its centre on it; NaN is outside.
    let g = Geometry {
        straighten: 30.0,
        uncropped: true,
        ..Geometry::default()
    };
    let (bw, bh) = output_size(&g, 1, (600, 400));
    let m = Mapper::new(&g, 1, None, (600, 400));
    for (x, y) in [(0, 0), (bw - 1, 0), (0, bh - 1), (bw - 1, bh - 1)] {
        assert!(!m.map_inside(x as f32, y as f32).1, "corner ({x}, {y})");
    }
    let (pos, inside) = m.map_inside((bw / 2) as f32, (bh / 2) as f32);
    assert!(inside);
    assert_eq!(pos, m.map((bw / 2) as f32, (bh / 2) as f32));
    assert!(!m.map_inside(f32::NAN, 5.0).1);
    // At 0° the canvas is the turned picture itself and every pixel is inside.
    let flat = Geometry {
        uncropped: true,
        crop: [0.5, 0.5, 0.2, 0.2],
        ..Geometry::default()
    };
    assert_eq!(output_size(&flat, 1, (60, 40)), (60, 40));
    let m = Mapper::new(&flat, 1, None, (60, 40));
    assert!(m.map_inside(0.0, 0.0).1 && m.map_inside(59.0, 39.0).1);
}

#[test]
fn s02_a57_crop_space() {
    let full = (6000usize, 4000usize);
    // 0°: the whole canvas, aspect of the turned picture.
    let g = Geometry {
        crop: [0.1, 0.1, 0.5, 0.5],
        ..Geometry::default()
    };
    assert_eq!(crop_space(&g, 1, full), ([0.0, 0.0, 1.0, 1.0], 1.5));
    assert_eq!(
        crop_space(&Geometry { rotate: 90, ..g }, 1, full),
        ([0.0, 0.0, 1.0, 1.0], 4000.0 / 6000.0)
    );
    assert_eq!(crop_space(&g, 6, full).1, 4000.0 / 6000.0);
    // 10°: the formula; the offsets are whole pixels.
    for rotate in [0, 90] {
        let g = Geometry {
            straighten: 10.0,
            rotate,
            ..g
        };
        let ((iw, ih), (bw, bh)) = canvas(&g, 1, full);
        let (r, aspect) = crop_space(&g, 1, full);
        let (fw, fh) = (bw as f64, bh as f64);
        let want = [
            (fw - iw as f64) / 2.0 / fw,
            (fh - ih as f64) / 2.0 / fh,
            iw as f64 / fw,
            ih as f64 / fh,
        ];
        assert_eq!(r, want, "rotate {rotate}");
        assert_eq!(aspect, iw as f64 / ih as f64);
        for (off, n) in [(r[0], fw), (r[1], fh)] {
            assert!(
                off > 0.0 && (off * n - (off * n).round()).abs() < 1e-6,
                "{off} * {n}"
            );
        }
        // Uncropped and crop flags are ignored.
        let u = Geometry {
            uncropped: true,
            crop: [0.3, 0.3, 0.3, 0.3],
            ..g
        };
        assert_eq!(crop_space(&u, 1, full), (r, aspect));
    }
    let a0 = crop_space(
        &Geometry {
            straighten: 10.0,
            ..g
        },
        1,
        full,
    )
    .1;
    let a90 = crop_space(
        &Geometry {
            straighten: 10.0,
            rotate: 90,
            ..g
        },
        1,
        full,
    )
    .1;
    assert!((a0 * a90 - 1.0).abs() < 1e-3, "{a0} {a90}");
}

// ---- perspective correction (keystone homography) ------------------------------------------------

#[test]
fn perspective_zero_is_identity() {
    let img = index_image(8, 6);
    let f = frame_of(&img);
    let ptr = f.px.as_ptr();
    let g = Geometry {
        vertical: 0.0,
        horizontal: 0.0,
        ..Geometry::default()
    };
    let out = apply(f, &g, 1, None);
    assert_eq!(out.px.as_ptr(), ptr);
    assert_eq!(output_size(&g, 1, (8, 6)), (8, 6));
    let m = Mapper::new(&g, 1, None, (8, 6));
    assert_eq!(m.map(3.5, 2.25), (3.5, 2.25));
    assert_eq!(m.map_forward(3.5, 2.25), (3.5, 2.25));
    assert_eq!(crop_space(&g, 1, (8, 6)), ([0.0, 0.0, 1.0, 1.0], 8.0 / 6.0));
}

#[test]
fn perspective_corners_and_sign() {
    let full = (300, 200);
    // Positive vertical: top becomes wider than bottom under forward mapping.
    let g_pos_v = Geometry {
        vertical: 50.0,
        ..Geometry::default()
    };
    let m = Mapper::new(&g_pos_v, 1, None, full);
    let tl = m.map_forward(0.0, 0.0);
    let tr = m.map_forward(300.0, 0.0);
    let bl = m.map_forward(0.0, 200.0);
    let br = m.map_forward(300.0, 200.0);
    let top_w = tr.0 - tl.0;
    let bot_w = br.0 - bl.0;
    assert!(
        top_w > bot_w * 1.2,
        "positive vertical must widen top: top_w={top_w}, bot_w={bot_w}"
    );
    // Symmetric about vertical centreline.
    let (ow, oh) = output_size(&g_pos_v, 1, full);
    let c = m.map_forward(150.0, 100.0);
    assert!((c.0 - ow as f32 / 2.0).abs() < 1e-4 && (c.1 - oh as f32 / 2.0).abs() < 1e-4);
    // In inverse mapping, the top row spans a narrower source width than the bottom row (stretched out).
    let inv_tl = m.map(0.0, 0.0);
    let inv_tr = m.map((ow - 1) as f32, 0.0);
    let inv_bl = m.map(0.0, (oh - 1) as f32);
    let inv_br = m.map((ow - 1) as f32, (oh - 1) as f32);
    assert!(
        (inv_tr.0 - inv_tl.0) < (inv_br.0 - inv_bl.0),
        "inverse top span must be narrower than bottom span"
    );

    // Negative vertical reverses the keystone: bottom wider than top.
    let g_neg_v = Geometry {
        vertical: -50.0,
        ..Geometry::default()
    };
    let m_neg = Mapper::new(&g_neg_v, 1, None, full);
    let top_w_neg = m_neg.map_forward(300.0, 0.0).0 - m_neg.map_forward(0.0, 0.0).0;
    let bot_w_neg = m_neg.map_forward(300.0, 200.0).0 - m_neg.map_forward(0.0, 200.0).0;
    assert!(
        bot_w_neg > top_w_neg * 1.2,
        "negative vertical must widen bottom: top={top_w_neg}, bot={bot_w_neg}"
    );

    // Positive horizontal: left edge becomes taller than right edge under forward mapping.
    let g_pos_h = Geometry {
        horizontal: 50.0,
        ..Geometry::default()
    };
    let mh = Mapper::new(&g_pos_h, 1, None, full);
    let left_h = mh.map_forward(0.0, 200.0).1 - mh.map_forward(0.0, 0.0).1;
    let right_h = mh.map_forward(300.0, 200.0).1 - mh.map_forward(300.0, 0.0).1;
    assert!(
        left_h > right_h * 1.2,
        "positive horizontal must widen left height: left={left_h}, right={right_h}"
    );

    // Negative horizontal: right edge becomes taller than left edge.
    let g_neg_h = Geometry {
        horizontal: -50.0,
        ..Geometry::default()
    };
    let mhn = Mapper::new(&g_neg_h, 1, None, full);
    let left_hn = mhn.map_forward(0.0, 200.0).1 - mhn.map_forward(0.0, 0.0).1;
    let right_hn = mhn.map_forward(300.0, 200.0).1 - mhn.map_forward(300.0, 0.0).1;
    assert!(
        right_hn > left_hn * 1.2,
        "negative horizontal must widen right height: left={left_hn}, right={right_hn}"
    );
}

#[test]
fn perspective_forward_inverse_round_trip() {
    let full = (320, 200);
    let cases = [
        (
            1u16,
            Geometry {
                vertical: 40.0,
                ..Geometry::default()
            },
        ),
        (
            1,
            Geometry {
                horizontal: -60.0,
                ..Geometry::default()
            },
        ),
        (
            1,
            Geometry {
                vertical: 75.0,
                horizontal: -50.0,
                ..Geometry::default()
            },
        ),
        (
            6,
            Geometry {
                rotate: 90,
                flip_h: true,
                straighten: 7.5,
                vertical: -35.0,
                horizontal: 45.0,
                crop: [0.1, 0.15, 0.7, 0.65],
                ..Geometry::default()
            },
        ),
    ];
    for (o, g) in cases {
        let m = Mapper::new(&g, o, None, full);
        let (ow, oh) = output_size(&g, o, full);
        for (fx, fy) in [(0.0, 0.0), (0.25, 0.75), (0.5, 0.5), (0.9, 0.2)] {
            let (ox, oy) = (fx * (ow - 1) as f32, fy * (oh - 1) as f32);
            let (sx, sy) = m.map(ox, oy);
            let (rx, ry) = m.map_forward(sx, sy);
            assert!(
                (rx - ox).abs() < 1e-3 && (ry - oy).abs() < 1e-3,
                "o={o} {g:?} ({ox},{oy}) -> ({sx},{sy}) -> ({rx},{ry})"
            );
            let (sx2, sy2) = m.map(rx, ry);
            assert!(
                (sx2 - sx).abs() < 1e-3 && (sy2 - sy).abs() < 1e-3,
                "o={o} {g:?} inverse round-trip"
            );
        }
    }
}

#[test]
fn perspective_crop_and_uncropped_stay_within_bounds() {
    let full = (240, 160);
    for (vertical, horizontal, straighten) in [
        (50.0f32, 0.0f32, 0.0f64),
        (0.0, -70.0, 0.0),
        (100.0, 100.0, 0.0),
        (-100.0, -100.0, 0.0),
        (40.0, -30.0, 6.0),
    ] {
        let kept = Geometry {
            vertical,
            horizontal,
            straighten,
            ..Geometry::default()
        };
        let (iw, ih) = output_size(&kept, 1, full);
        assert!(iw >= 1 && ih >= 1 && iw <= full.0 && ih <= full.1);
        let mk = Mapper::new(&kept, 1, None, full);
        // Every pixel in the kept frame (and any sub-crop of it) maps inside the source image.
        for j in (0..ih).step_by(3).chain([ih - 1]) {
            for i in (0..iw).step_by(3).chain([iw - 1]) {
                let ((sx, sy), inside) = mk.map_inside(i as f32, j as f32);
                assert!(
                    inside && sx.is_finite() && sy.is_finite(),
                    "v={vertical} h={horizontal} s={straighten}: ({i},{j}) -> ({sx},{sy}) inside={inside}"
                );
            }
        }
        // Sub-crop stays strictly inside source bounds too.
        let cropped = Geometry {
            crop: [0.15, 0.2, 0.6, 0.5],
            ..kept
        };
        let (cw, ch) = output_size(&cropped, 1, full);
        let mc = Mapper::new(&cropped, 1, None, full);
        for (i, j) in [(0, 0), (cw - 1, 0), (0, ch - 1), (cw - 1, ch - 1)] {
            assert!(mc.map_inside(i as f32, j as f32).1);
        }
        // Uncropped canvas matches kept pixels bit-for-bit at whole-pixel offsets and crop_space is valid.
        let un = Geometry {
            uncropped: true,
            ..cropped
        };
        let (bw, bh) = output_size(&un, 1, full);
        assert!(bw >= iw && bh >= ih && (bw - iw) % 2 == 0 && (bh - ih) % 2 == 0);
        let (dx, dy) = ((bw - iw) / 2, (bh - ih) / 2);
        let mu = Mapper::new(&un, 1, None, full);
        for (i, j) in [(0, 0), (iw / 2, ih / 2), (iw - 1, ih - 1)] {
            let a = mk.map(i as f32, j as f32);
            let b = mu.map((i + dx) as f32, (j + dy) as f32);
            assert_eq!(
                (a.0.to_bits(), a.1.to_bits()),
                (b.0.to_bits(), b.1.to_bits())
            );
        }
        let ([rx, ry, rw, rh], aspect) = crop_space(&cropped, 1, full);
        assert!(
            rx >= 0.0
                && ry >= 0.0
                && rw > 0.0
                && rh > 0.0
                && rx + rw <= 1.0 + 1e-9
                && ry + rh <= 1.0 + 1e-9,
            "invalid crop_space: [{rx}, {ry}, {rw}, {rh}]"
        );
        assert!((aspect - iw as f64 / ih as f64).abs() < 1e-9);

        // view_to_source matches output_to_source exactly at fractional pixel centres (full crop)
        // and within crop-truncation slack on a sub-crop.
        for (i, j) in [(0, 0), (iw / 2, ih / 2), (iw - 1, ih - 1)] {
            let (px, py) = (i as f32 + 0.5, j as f32 + 0.5);
            let (vu, vv) = view_to_source(px / iw as f32, py / ih as f32, &kept, 1, full.0, full.1);
            let (ox, oy) = output_to_source(px, py, &kept, 1, None, full);
            assert!(
                (vu * full.0 as f32 - ox).abs() < 1e-2 && (vv * full.1 as f32 - oy).abs() < 1e-2,
                "v={vertical} h={horizontal} ({i},{j}): view ({}, {}) vs output ({ox}, {oy})",
                vu * full.0 as f32,
                vv * full.1 as f32
            );
        }
        for (i, j) in [(0, 0), (cw / 2, ch / 2), (cw - 1, ch - 1)] {
            let (u, v) = ((i as f32 + 0.5) / cw as f32, (j as f32 + 0.5) / ch as f32);
            let (vu, vv) = view_to_source(u, v, &cropped, 1, full.0, full.1);
            let (ox, oy) = output_to_source(i as f32, j as f32, &cropped, 1, None, full);
            assert!(
                (vu * full.0 as f32 - ox).abs() <= 3.0 && (vv * full.1 as f32 - oy).abs() <= 3.0,
                "v={vertical} h={horizontal} cropped ({i},{j}): view ({}, {}) vs output ({ox}, {oy})",
                vu * full.0 as f32,
                vv * full.1 as f32
            );
        }
    }
}
