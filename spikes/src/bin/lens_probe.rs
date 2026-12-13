// SPDX-License-Identifier: GPL-3.0-or-later
//! Lens probe: does the camera JPEG brighten the corners the way the ARW's vignetting knots say,
//! and does the ARW's lateral CA match the red/blue scale the CA knots give?
//! Usage: lens_probe <raw>... (the paired .JPG next to each). Prints markdown tables.
//!
//! Vignetting: the RAW is decoded (scene-linear, no exposure), undistorted with rawflow's lens
//! mapping, cropped to the JPEG's aspect and box-averaged to 300×200, as is the JPEG (linearised).
//! A tone map T (RAW luma → JPEG luma) is fitted on the centre (r < 0.3); in each radius ring the
//! camera's gain is the median of T⁻¹(J) / x. Knots at i/(n−1) (rawflow's distortion convention)
//! and at (i+0.5)/(n−1) (darktable's) are both printed.
//!
//! CA: on the undistorted RAW, for pixels at r > 0.6 the red (blue) plane's gradient is matched
//! to green's under a radial scale; the best scale is compared with the knots at the ring's
//! mean radius.
use rawflow_core::geometry::{self, Geometry};
use rawflow_core::render::{self, Frame32, WbPreset};
use std::path::Path;

/// A Sony SubIFD correction tag (SSHORT[count]): the `n·per` values after the leading count `n`.
fn sony_tag(b: &[u8], tag: u16, per: usize) -> Option<Vec<i16>> {
    let t = rawflow_core::tiff::Tiff::new(b)?;
    for sub in t.sub_ifds() {
        let Some((ty, count, f)) = t.entry(sub, tag) else {
            continue;
        };
        if ty != 8 || !(2..=33).contains(&count) {
            continue;
        }
        let off = t.u32(f)? as usize;
        let v: Vec<i16> = (0..count as usize)
            .filter_map(|i| t.u16(off + 2 * i).map(|x| x as i16))
            .collect();
        let n = *v.first()? as usize;
        if n < 2 * per || n >= v.len() || n % per != 0 {
            return None;
        }
        return v.get(1..=n).map(<[i16]>::to_vec);
    }
    None
}

/// CA knots (0x7035): red and blue radius scale against green, `1 + v / 2^21` (darktable exif.cc/lens.cc).
fn sony_ca(b: &[u8]) -> Option<[Vec<f32>; 2]> {
    let v = sony_tag(b, 0x7035, 2)?;
    let (r, bl) = v.split_at(v.len() / 2);
    let k = |s: &[i16]| s.iter().map(|&x| 1.0 + x as f32 / 2_097_152.0).collect();
    Some([k(r), k(bl)])
}

/// Vignetting knots (0x7032) as the gain that undoes the falloff: `2^(2^(v / 2^13) − 1)`, the inverse
/// of darktable's `vig = 2^(1 − 2^(v / 2^13))` (lens.cc, v1, squared form).
fn sony_vignetting(b: &[u8]) -> Option<Vec<f32>> {
    let v = sony_tag(b, 0x7032, 1)?;
    Some(
        v.iter()
            .map(|&x| (2f32.powf(x as f32 / 8192.0) - 1.0).exp2())
            .collect(),
    )
}

const OW: usize = 300;
const OH: usize = 200;

fn interp(k: &[f32], r: f32, half: bool) -> f32 {
    let n = k.len() as f32 - 1.0;
    let t = if half { r * n - 0.5 } else { r * n };
    let t = t.clamp(0.0, n);
    let i = (t as usize).min(k.len() - 2);
    k[i] + (k[i + 1] - k[i]) * (t - i as f32)
}

fn lin(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Box average of the centred `aw × ah` window of `px` (`w` wide) to `OW × OH`.
fn shrink(px: &[[f32; 3]], w: usize, h: usize, aw: usize, ah: usize) -> Vec<[f32; 3]> {
    let (x0, y0) = ((w - aw) / 2, (h - ah) / 2);
    let mut out = vec![[0f32; 3]; OW * OH];
    for (j, row) in out.chunks_mut(OW).enumerate() {
        for (i, o) in row.iter_mut().enumerate() {
            let (xa, xb) = (x0 + i * aw / OW, x0 + (i + 1) * aw / OW);
            let (ya, yb) = (y0 + j * ah / OH, y0 + (j + 1) * ah / OH);
            let mut s = [0f32; 3];
            for y in ya..yb {
                for x in xa..xb {
                    let p = px[y * w + x];
                    for k in 0..3 {
                        s[k] += p[k];
                    }
                }
            }
            let n = ((xb - xa) * (yb - ya)) as f32;
            *o = s.map(|v| v / n);
        }
    }
    out
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    let n = v.len() / 2;
    *v.select_nth_unstable_by(n, f32::total_cmp).1
}

fn main() {
    for a in std::env::args().skip(1) {
        let f = Path::new(&a);
        let buf = std::fs::read(f).unwrap();
        let vig = sony_vignetting(&buf);
        let ca = sony_ca(&buf);
        let l = render::decode(f, WbPreset::default()).unwrap();
        let (w, h) = (l.w, l.h);
        // Noise by position on the raw decode: a digital gain g raises the √-domain σ by about √g.
        {
            let c = 800usize;
            let crop = |x0: usize, y0: usize| -> Vec<[f32; 3]> {
                (0..c)
                    .flat_map(|j| l.px[(y0 + j) * w + x0..][..c].to_vec())
                    .collect()
            };
            let s = |x0, y0| render::nr_sigma(&crop(x0, y0), c, c)[1];
            let mid = s((w - c) / 2, (h - c) / 2);
            let corners = [s(0, 0), s(w - c, 0), s(0, h - c), s(w - c, h - c)];
            println!(
                "\nnoise σ (G plane, √): centre {mid:.5}, corners ÷ centre {:?}",
                corners.map(|v| (v / mid * 100.0).round() / 100.0)
            );
        }
        let mut l = l;
        if std::env::var_os("DIVIDE").is_some() {
            if let Some(v) = &vig {
                let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
                let rm = (cx * cx + cy * cy).sqrt();
                for (i, p) in l.px.iter_mut().enumerate() {
                    let (x, y) = ((i % w) as f32 - cx, (i / w) as f32 - cy);
                    let g = interp(v, (x * x + y * y).sqrt() / rm, false);
                    *p = p.map(|c| c / g);
                }
                println!("(RAW divided by the knot gain: the measured column should now read ≈ 1 / knots)");
            }
        }
        let und = geometry::apply(
            Frame32 { px: l.px, w, h },
            &Geometry::default(),
            1,
            l.knots.as_deref(),
        );
        let jpg = image::open(f.with_extension("JPG")).unwrap().to_rgb8();
        let (jw, jh) = (jpg.width() as usize, jpg.height() as usize);
        println!("\n### {} (decode {w}×{h}, JPEG {jw}×{jh})\n", f.display());
        let Some(vig) = vig else {
            println!("no vignetting knots");
            continue;
        };
        // Same aspect as the JPEG, the largest centred window of the decode.
        let (aw, ah) = if w * jh > h * jw {
            (h * jw / jh, h)
        } else {
            (w, w * jh / jw)
        };
        let r_small = shrink(&und.px, und.w, und.h, aw, ah);
        let jpx: Vec<[f32; 3]> = jpg.pixels().map(|p| p.0.map(lin)).collect();
        let j_small = shrink(&jpx, jw, jh, jw, jh);
        let (cx, cy) = ((OW as f32 - 1.0) / 2.0, (OH as f32 - 1.0) / 2.0);
        let rmax = (cx * cx + cy * cy).sqrt();
        let rad = |i: usize| {
            let (x, y) = ((i % OW) as f32 - cx, (i / OW) as f32 - cy);
            (x * x + y * y).sqrt() / rmax
        };
        // Tone map on the centre: log-x bins, median J.
        let pairs: Vec<(f32, f32)> = (0..OW * OH)
            .filter(|&i| rad(i) < 0.3)
            .map(|i| (luma(r_small[i]), luma(j_small[i])))
            .filter(|p| p.0 > 1e-4 && p.1 > 1e-4 && p.1 < 0.95)
            .collect();
        let (lo, hi) = pairs.iter().fold((f32::MAX, f32::MIN), |a, p| {
            (a.0.min(p.0.ln()), a.1.max(p.0.ln()))
        });
        const NB: usize = 24;
        let mut bins: Vec<Vec<f32>> = vec![Vec::new(); NB];
        let mut bx: Vec<Vec<f32>> = vec![Vec::new(); NB];
        for &(x, j) in &pairs {
            let b = (((x.ln() - lo) / (hi - lo)) * NB as f32).min(NB as f32 - 1.0) as usize;
            bins[b].push(j);
            bx[b].push(x);
        }
        // (x, J) knots, monotone by a running max; T⁻¹ by linear interpolation.
        let mut lut: Vec<(f32, f32)> = Vec::new();
        for (b, x) in bins.iter_mut().zip(bx.iter_mut()) {
            if b.len() >= 20 {
                let (mx, mj) = (median(x), median(b));
                let mj = lut.last().map_or(mj, |l: &(f32, f32)| mj.max(l.1 + 1e-6));
                lut.push((mx, mj));
            }
        }
        let inv = |j: f32| -> Option<f32> {
            lut.windows(2)
                .find(|w| j >= w[0].1 && j <= w[1].1)
                .map(|w| {
                    let t = (j - w[0].1) / (w[1].1 - w[0].1);
                    w[0].0 + (w[1].0 - w[0].0) * t
                })
        };
        println!(
            "tone-map knots on the centre: {}; vignetting gain knots: {:?}",
            lut.len(),
            vig.iter()
                .map(|g| (g * 1000.0).round() / 1000.0)
                .collect::<Vec<_>>()
        );
        println!("\n| r | pixels | measured gain | knots at i/(n−1) | at (i+0.5)/(n−1) |\n|---|---|---|---|---|");
        for ring in 0..10 {
            let (a, b) = (ring as f32 / 10.0, (ring + 1) as f32 / 10.0);
            let mut g: Vec<f32> = (0..OW * OH)
                .filter(|&i| (a..b).contains(&rad(i)))
                .filter_map(|i| {
                    let x = luma(r_small[i]);
                    (x > 1e-4).then_some(())?;
                    inv(luma(j_small[i])).map(|xi| xi / x)
                })
                .collect();
            let n = g.len();
            let m = median(&mut g);
            let mid = (a + b) / 2.0;
            println!(
                "| {mid:.2} | {n} | {m:.3} | {:.3} | {:.3} |",
                interp(&vig, mid, false),
                interp(&vig, mid, true)
            );
        }
        // CA: radial scale of R and B against G on the undistorted full frame.
        let Some(ca) = ca else {
            println!("no CA knots");
            continue;
        };
        let (fw, fh) = (und.w, und.h);
        let (fcx, fcy) = ((fw as f32 - 1.0) / 2.0, (fh as f32 - 1.0) / 2.0);
        let frmax = (fcx * fcx + fcy * fcy).sqrt();
        let plane = |c: usize| -> Vec<f32> { und.px.iter().map(|p| p[c].max(1e-6).ln()).collect() };
        let (pr, pg, pb) = (plane(0), plane(1), plane(2));
        let at = |p: &[f32], x: f32, y: f32| -> f32 {
            let (x0, y0) = (x.floor() as usize, y.floor() as usize);
            let (fx, fy) = (x - x0 as f32, y - y0 as f32);
            let g = |xx: usize, yy: usize| p[yy.min(fh - 1) * fw + xx.min(fw - 1)];
            (g(x0, y0) * (1.0 - fx) + g(x0 + 1, y0) * fx) * (1.0 - fy)
                + (g(x0, y0 + 1) * (1.0 - fx) + g(x0 + 1, y0 + 1) * fx) * fy
        };
        // Strong radial-gradient green pixels in the outer ring, every 3rd pixel.
        let mut pts = Vec::new();
        let mut rsum = 0f32;
        for y in (2..fh - 2).step_by(3) {
            for x in (2..fw - 2).step_by(3) {
                let (dx, dy) = (x as f32 - fcx, y as f32 - fcy);
                let r = (dx * dx + dy * dy).sqrt() / frmax;
                if r < 0.6 {
                    continue;
                }
                let gx = pg[y * fw + x + 1] - pg[y * fw + x - 1];
                let gy = pg[(y + 1) * fw + x] - pg[(y - 1) * fw + x];
                let radial = (gx * dx + gy * dy).abs() / (dx * dx + dy * dy).sqrt();
                if radial > 1.0 {
                    pts.push((x, y));
                    rsum += r;
                }
            }
        }
        let rmean = rsum / pts.len().max(1) as f32;
        let all_pts = pts.clone();
        let fit = |p: &[f32]| -> f32 {
            let mut best = (0f32, f32::MAX);
            for k in -40..=40 {
                let s = 1.0 + k as f32 * 0.0001;
                let e: f32 = pts
                    .iter()
                    .map(|&(x, y)| {
                        let (sx, sy) = (fcx + (x as f32 - fcx) * s, fcy + (y as f32 - fcy) * s);
                        let (gv, cv) = (pg[y * fw + x], at(p, sx, sy));
                        (cv - gv - 0.0).abs()
                    })
                    .sum();
                if e < best.1 {
                    best = (s, e);
                }
            }
            best.0
        };
        // Remove the per-plane mean offset first (colour), so only position matters.
        let off = |p: &[f32]| -> f32 {
            let mut d: Vec<f32> = pts
                .iter()
                .map(|&(x, y)| p[y * fw + x] - pg[y * fw + x])
                .collect();
            median(&mut d)
        };
        // The same fit on the camera JPEG (linearised), when it has the decode's size: a JPEG with CA
        // corrected fits 1.0000; the RAW then needs the scale the JPEG removed.
        let jfit = if (jw, jh) == (fw, fh) {
            let jp = |c: usize| -> Vec<f32> { jpx.iter().map(|p| p[c].max(1e-6).ln()).collect() };
            let (jr, jg, jb) = (jp(0), jp(1), jp(2));
            let fitj = |p: &[f32]| -> f32 {
                let mut d: Vec<f32> = pts
                    .iter()
                    .map(|&(x, y)| p[y * fw + x] - jg[y * fw + x])
                    .collect();
                let o = median(&mut d);
                let mut best = (0f32, f32::MAX);
                for k in -40..=40 {
                    let s = 1.0 + k as f32 * 0.0001;
                    let e: f32 = pts
                        .iter()
                        .map(|&(x, y)| {
                            let (sx, sy) = (fcx + (x as f32 - fcx) * s, fcy + (y as f32 - fcy) * s);
                            (at(p, sx, sy) - o - jg[y * fw + x]).abs()
                        })
                        .sum();
                    if e < best.1 {
                        best = (s, e);
                    }
                }
                best.0
            };
            format!("JPEG R {:.4}, B {:.4}", fitj(&jr), fitj(&jb))
        } else {
            "JPEG size differs".into()
        };
        println!("CA on the JPEG: {jfit}");
        let (or, ob) = (off(&pr), off(&pb));
        let pr2: Vec<f32> = pr.iter().map(|v| v - or).collect();
        let pb2: Vec<f32> = pb.iter().map(|v| v - ob).collect();
        // Per ring: grid 1e-4 over ±0.003, then a parabola through the best three.
        let fit_fine = |p: &[f32], ring: &[(usize, usize)]| -> f32 {
            let err = |s: f32| -> f32 {
                ring.iter()
                    .map(|&(x, y)| {
                        let (sx, sy) = (fcx + (x as f32 - fcx) * s, fcy + (y as f32 - fcy) * s);
                        (at(p, sx, sy) - pg[y * fw + x]).abs()
                    })
                    .sum()
            };
            let e: Vec<(f32, f32)> = (-30..=30)
                .map(|k| 1.0 + k as f32 * 1e-4)
                .map(|s| (s, err(s)))
                .collect();
            let i = (1..e.len() - 1)
                .min_by(|&a, &b| e[a].1.total_cmp(&e[b].1))
                .unwrap();
            let (a, b, c) = (e[i - 1].1, e[i].1, e[i + 1].1);
            let d = a - 2.0 * b + c;
            e[i].0
                + if d > 0.0 {
                    0.5 * (a - c) / d * 1e-4
                } else {
                    0.0
                }
        };
        println!("\n| ring | edge px | R fit | R knots i/(n−1) | (i+0.5)/(n−1) | B fit | B knots | (i+0.5) |\n|---|---|---|---|---|---|---|---|");
        for ring in 6..10 {
            let (a, b) = (ring as f32 / 10.0, (ring + 1) as f32 / 10.0);
            let rp: Vec<(usize, usize)> = all_pts
                .iter()
                .copied()
                .filter(|&(x, y)| {
                    let (dx, dy) = (x as f32 - fcx, y as f32 - fcy);
                    (a..b).contains(&((dx * dx + dy * dy).sqrt() / frmax))
                })
                .collect();
            if rp.len() < 500 {
                continue;
            }
            let mid = (a + b) / 2.0;
            println!(
                "| {mid:.2} | {} | {:.5} | {:.5} | {:.5} | {:.5} | {:.5} | {:.5} |",
                rp.len(),
                fit_fine(&pr2, &rp),
                interp(&ca[0], mid, false),
                interp(&ca[0], mid, true),
                fit_fine(&pb2, &rp),
                interp(&ca[1], mid, false),
                interp(&ca[1], mid, true),
            );
        }
        println!(
            "\nCA: {} edge pixels at r > 0.6 (mean r {rmean:.2}); best scale R {:.4}, B {:.4}; knots at mean r: R {:.4} / {:.4}, B {:.4} / {:.4} (i/(n−1) / (i+0.5)/(n−1))",
            pts.len(),
            fit(&pr2),
            fit(&pb2),
            interp(&ca[0], rmean, false),
            interp(&ca[0], rmean, true),
            interp(&ca[1], rmean, false),
            interp(&ca[1], rmean, true),
        );
    }
}
