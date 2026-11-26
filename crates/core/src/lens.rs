// SPDX-License-Identifier: GPL-3.0-or-later
//! Lens distortion correction from the camera's own data. Sony writes per-shot correction knots
//! in the ARW (SubIFD tag 0x7037 `DistortionCorrParams`): `n` values over the radius from the
//! centre (0) to the corner (1), each a scale `1 + v / 2^14`. The camera's JPEG is corrected with
//! them; without this, renders look more barrel-shaped ("fisheye") than the camera preview.
//! Interpretation follows darktable's embedded-metadata lens correction (GPL-3.0, src/iop/lens.cc).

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
        let n = v[0] as usize;
        if n < 2 || n + 1 > v.len() || v[1..=n].iter().all(|&x| x == 0) {
            return None;
        }
        return Some(v[1..=n].iter().map(|&x| 1.0 + x as f32 / 16384.0).collect());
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
    let t = r.clamp(0.0, 1.0) * (k.len() - 1) as f32;
    let i = (t as usize).min(k.len() - 2);
    k[i] + (k[i + 1] - k[i]) * (t - i as f32)
}

/// Undistort: each output pixel at radius r samples the source at r · factor(r) (about the
/// image centre, radius normalised to the half diagonal). Then the result is scaled so the frame
/// edge just touches the sensor edge, as the camera does: barrel correction zooms out (keeps
/// the full field), pincushion correction zooms in (no empty borders). Checked against the
/// camera's JPEG in `lens_vs_camera`.
pub fn undistort(img: &image::RgbImage, k: &[f32]) -> image::RgbImage {
    let (w, h) = (img.width() as f32, img.height() as f32);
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
    let zoom = 1.0 / over;
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let (dx, dy) = ((x as f32 - cx) * zoom, (y as f32 - cy) * zoom);
        let f = factor(k, (dx * dx + dy * dy).sqrt() / rmax);
        image::Rgb(crate::render::bilinear(img, cx + dx * f, cy + dy * f))
    })
}

#[cfg(test)]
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
}

/// Alignment check against the camera's corrected JPEG preview: NCC of edge maps for the
/// uncorrected render, the correction as implemented, and its inverse.
/// `RAWFLOW_SAMPLES="a.ARW …" cargo test -p rawflow-core --release lens_vs_camera -- --ignored --nocapture`
#[test]
#[ignore]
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
