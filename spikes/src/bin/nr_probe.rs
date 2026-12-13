// SPDX-License-Identifier: GPL-3.0-or-later
//! NR probe: how much noise does `detail.nr` remove on real high-ISO RAWs, what detail does it take, how
//! fast is it, and how does an à-trous wavelet prototype compare.
//! Usage: nr_probe <out dir> <raw>... Writes a side-by-side PNG per RAW; prints a markdown table.
use rawflow_core::look::Params;
use rawflow_core::render::{self, WbPreset};
use rayon::prelude::*;
use std::path::Path;
use std::time::Instant;

const CROP: usize = 640;

fn luma(c: &[f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Immerkær (1996) noise sigma of one plane: |Laplacian-difference kernel| sum, robust to texture.
fn immerkaer(p: &[f32], w: usize, h: usize) -> f32 {
    let mut s = 0f64;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let g = |dx: isize, dy: isize| {
                p[(y as isize + dy) as usize * w + (x as isize + dx) as usize] as f64
            };
            let v = g(-1, -1) - 2.0 * g(0, -1) + g(1, -1) - 2.0 * g(-1, 0) + 4.0 * g(0, 0)
                - 2.0 * g(1, 0)
                + g(-1, 1)
                - 2.0 * g(0, 1)
                + g(1, 1);
            s += v.abs();
        }
    }
    (s * (std::f64::consts::PI / 2.0).sqrt() / (6.0 * ((w - 2) * (h - 2)) as f64)) as f32
}

/// `p` box-averaged by 4 (mid-frequency "blotch" noise shows here, not at full scale).
fn down4(p: &[f32], w: usize) -> Vec<f32> {
    let n = w / 4;
    (0..n * n)
        .map(|i| {
            let (x, y) = (i % n * 4, i / n * 4);
            (0..16).map(|j| p[(y + j / 4) * w + x + j % 4]).sum::<f32>() / 16.0
        })
        .collect()
}

/// Display planes of a frame: Y, Cb, Cr (BT.709, on the encoded values).
fn planes(f: &[[f32; 3]]) -> [Vec<f32>; 3] {
    let y: Vec<f32> = f.iter().map(luma).collect();
    let cb = f.iter().zip(&y).map(|(c, y)| (c[2] - y) / 1.8556).collect();
    let cr = f.iter().zip(&y).map(|(c, y)| (c[0] - y) / 1.5748).collect();
    [y, cb, cr]
}

/// Residual RMS (input − output luma) on the flattest half and the 10% strongest-gradient pixels of
/// the output. Edge/flat ≫ 1 means the filter took edges and texture, not only noise.
fn residual_split(a: &[f32], b: &[f32], w: usize, h: usize) -> (f32, f32) {
    let mut g: Vec<(f32, f32)> = Vec::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let gx = b[i + 1] - b[i - 1];
            let gy = b[i + w] - b[i - w];
            g.push(((gx * gx + gy * gy).sqrt(), a[i] - b[i]));
        }
    }
    g.sort_by(|p, q| p.0.total_cmp(&q.0));
    let rms = |s: &[(f32, f32)]| (s.iter().map(|p| p.1 * p.1).sum::<f32>() / s.len() as f32).sqrt();
    let n = g.len();
    (rms(&g[..n / 2]), rms(&g[n * 9 / 10..]))
}

// ---------- prototype: à-trous B3 wavelet shrinkage in a variance-stabilised opponent space ----------

/// One à-trous B3-spline smoothing at hole `step`, separable, mirrored edges.
fn atrous(src: &[f32], w: usize, h: usize, step: usize) -> Vec<f32> {
    const K: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let m = |i: isize, n: usize| -> usize {
        let n = n as isize;
        let mut i = i;
        if i < 0 {
            i = -i;
        }
        if i >= n {
            i = 2 * n - 2 - i;
        }
        i.clamp(0, n - 1) as usize
    };
    let mut tmp = vec![0f32; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            row[x] = K
                .iter()
                .enumerate()
                .map(|(j, k)| k * src[y * w + m(x as isize + (j as isize - 2) * step as isize, w)])
                .sum();
        }
    });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            row[x] = K
                .iter()
                .enumerate()
                .map(|(j, k)| k * tmp[m(y as isize + (j as isize - 2) * step as isize, h) * w + x])
                .sum();
        }
    });
    out
}

/// Noise sigma of each à-trous detail band for unit white noise (B3 spline; Starck & Murtagh).
const BAND: [f32; 5] = [0.890, 0.201, 0.086, 0.042, 0.021];

/// Soft-threshold the detail bands of `p`; `sigma` is the plane's noise in this domain, `k` the
/// strength per band (0 = keep).
fn shrink(p: &mut Vec<f32>, w: usize, h: usize, sigma: f32, k: [f32; 5]) {
    let mut c = p.clone();
    let mut acc = vec![0f32; w * h];
    for (l, (&b, &kk)) in BAND.iter().zip(&k).enumerate() {
        let s = atrous(&c, w, h, 1 << l);
        let t = kk * b * sigma;
        acc.par_iter_mut()
            .zip(c.par_iter().zip(&s))
            .for_each(|(a, (c, s))| {
                let d = c - s;
                *a += d.signum() * (d.abs() - t).max(0.0);
            });
        c = s;
    }
    p.par_iter_mut()
        .zip(c.par_iter().zip(&acc))
        .for_each(|(o, (c, a))| *o = c + a);
}

/// Robust noise sigma: MAD of the finest à-trous band / 0.6745 / its unit-noise sigma.
fn mad_sigma(p: &[f32], w: usize, h: usize) -> f32 {
    let s = atrous(p, w, h, 1);
    let mut d: Vec<f32> = p.iter().zip(&s).map(|(a, b)| (a - b).abs()).collect();
    let n = d.len() / 2;
    let m = *d.select_nth_unstable_by(n, |a, b| a.total_cmp(b)).1;
    m / 0.6745 / BAND[0]
}

/// Prototype on clamped scene-linear pixels: sqrt (Poisson-ish variance stabilisation), opponent
/// Y/C1/C2, wavelet shrink (luma gentle, chroma hard and deep), back.
fn proto(px: &mut [[f32; 3]], w: usize, h: usize, luma_k: f32, chroma_k: f32) {
    let s: Vec<[f32; 3]> = px
        .par_iter()
        .map(|c| c.map(|v| v.max(0.0).sqrt()))
        .collect();
    let mut y: Vec<f32> = s.iter().map(|c| (c[0] + c[1] + c[2]) / 3.0).collect();
    let mut c1: Vec<f32> = s.iter().map(|c| (c[0] - c[2]) / 2.0).collect();
    let mut c2: Vec<f32> = s.iter().map(|c| (2.0 * c[1] - c[0] - c[2]) / 4.0).collect();
    let (sy, s1, s2) = (
        mad_sigma(&y, w, h),
        mad_sigma(&c1, w, h),
        mad_sigma(&c2, w, h),
    );
    // Unbiased inverse: E[s²] = E[s]² + σ², so add back each sqrt channel's noise variance.
    let var: [f32; 3] = if std::env::var_os("BIASFIX").is_some() {
        [0, 1, 2].map(|k| {
            let ch: Vec<f32> = s.iter().map(|c| c[k]).collect();
            mad_sigma(&ch, w, h).powi(2)
        })
    } else {
        [0.0; 3]
    };
    shrink(
        &mut y,
        w,
        h,
        sy,
        [luma_k, luma_k * 0.8, luma_k * 0.5, 0.0, 0.0],
    );
    shrink(&mut c1, w, h, s1, [chroma_k; 5]);
    shrink(&mut c2, w, h, s2, [chroma_k; 5]);
    px.par_iter_mut().enumerate().for_each(|(i, o)| {
        let (y, a, b) = (y[i], c1[i], c2[i]);
        let r = y + a - 2.0 * b / 3.0;
        let g = y + 4.0 * b / 3.0;
        let bl = y - a - 2.0 * b / 3.0;
        let v = [r, g, bl];
        *o = [0, 1, 2].map(|k| v[k].max(0.0).powi(2) + var[k]);
    });
}

/// Mean signed change per channel (display values) over the darkest 10% of the unfiltered frame,
/// ranked by its 9×9 box-blurred luma (ranking by noisy luma would favour pixels with negative noise).
fn dark_shift(a: &[[f32; 3]], b: &[[f32; 3]]) -> [f32; 3] {
    let y: Vec<f32> = a.iter().map(luma).collect();
    let bl = |i: usize| -> f32 {
        let (x, yy) = ((i % CROP) as isize, (i / CROP) as isize);
        let mut s = 0.0;
        for dy in -4..=4isize {
            for dx in -4..=4isize {
                let (u, v) = (
                    (x + dx).clamp(0, CROP as isize - 1),
                    (yy + dy).clamp(0, CROP as isize - 1),
                );
                s += y[v as usize * CROP + u as usize];
            }
        }
        s
    };
    let key: Vec<f32> = (0..a.len()).map(bl).collect();
    let mut idx: Vec<usize> = (0..a.len()).collect();
    idx.sort_by(|&i, &j| key[i].total_cmp(&key[j]));
    let d = &idx[..a.len() / 10];
    let mut s = [0f32; 3];
    for &i in d {
        for c in 0..3 {
            s[c] += b[i][c] - a[i][c];
        }
    }
    s.map(|v| v / d.len() as f32)
}

/// Usage: nr_probe <out dir> <iso:raw>...
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = Path::new(&args[0]);
    std::fs::create_dir_all(out).unwrap();
    println!("| file | ISO | variant | σY | σC | σY÷4 | σC÷4 | flat res. | edge res. | edge/flat | dark shift R,G,B ×1000 | full-image ms (3 runs) |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    for a in &args[1..] {
        let (iso, f) = a.split_once(':').unwrap();
        let f = Path::new(f);
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let lin = render::decode(f, WbPreset::default()).unwrap();
        let (w, h) = (lin.w, lin.h);
        let ev = render::auto_exposure_ev(&lin.px);
        let (ox, oy) = ((w - CROP) / 2, (h - CROP) / 2);
        let crop: Vec<[f32; 3]> = (0..CROP)
            .flat_map(|y| lin.px[(oy + y) * w + ox..(oy + y) * w + ox + CROP].to_vec())
            .collect();
        let dev = |mut px: Vec<[f32; 3]>, p: &Params| {
            render::develop_region(
                &mut px,
                CROP,
                CROP,
                (ox as u32, oy as u32),
                (w as u32, h as u32),
                ev,
                p,
                None,
                0,
                None,
                1.0,
                true,
            )
            .px
        };
        let base = dev(crop.clone(), &Params::default());
        let bp = planes(&base);
        let mut panels = vec![base.clone()];
        let row = |label: &str, fr: &[[f32; 3]], ms: &str| {
            let p = planes(fr);
            let (fl, ed) = residual_split(&bp[0], &p[0], CROP, CROP);
            let ds = dark_shift(&base, fr).map(|v| v * 1000.0);
            println!(
                "| {name} | {iso} | {label} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.2} | {:+.1}, {:+.1}, {:+.1} | {ms} |",
                immerkaer(&p[0], CROP, CROP),
                immerkaer(&p[1], CROP, CROP) + immerkaer(&p[2], CROP, CROP),
                immerkaer(&down4(&p[0], CROP), CROP / 4, CROP / 4),
                immerkaer(&down4(&p[1], CROP), CROP / 4, CROP / 4) + immerkaer(&down4(&p[2], CROP), CROP / 4, CROP / 4),
                fl, ed, ed / fl.max(1e-9), ds[0], ds[1], ds[2]
            );
        };
        let time = |f: &dyn Fn(&mut Vec<[f32; 3]>)| -> String {
            (0..3)
                .map(|_| {
                    let mut full: Vec<[f32; 3]> =
                        lin.px.iter().map(|v| v.map(|x| x.max(0.0))).collect();
                    let t = Instant::now();
                    f(&mut full);
                    format!("{:.0}", t.elapsed().as_secs_f64() * 1e3)
                })
                .collect::<Vec<_>>()
                .join(" / ")
        };
        row("none", &base, "");
        let timed = |v: &str| {
            std::env::var_os("NOTIME").is_none() && matches!(v, "bilateral 100/100" | "wavelet 2/3")
        };
        for l in [25.0f32, 50.0, 75.0, 100.0] {
            let label = format!("bilateral {l}/100");
            let fr = dev(
                crop.clone(),
                &Params {
                    nr_luma: l,
                    nr_color: 100.0,
                    ..Params::default()
                },
            );
            let ms = if timed(&label) {
                time(&|px| render::denoise(px, w, h, l, 100.0, 1.0))
            } else {
                String::new()
            };
            row(&label, &fr, &ms);
            if l == 100.0 {
                panels.push(fr);
            }
        }
        for lk in [0.5f32, 1.0, 1.5, 2.0, 3.0] {
            let label = format!("wavelet {lk}/3");
            let mut c = crop
                .iter()
                .map(|v| v.map(|x| x.max(0.0)))
                .collect::<Vec<_>>();
            proto(&mut c, CROP, CROP, lk, 3.0);
            let fr = dev(c, &Params::default());
            let ms = if timed("wavelet 2/3") && lk == 2.0 {
                time(&|px| proto(px, w, h, 2.0, 3.0))
            } else {
                String::new()
            };
            row(&label, &fr, &ms);
            if lk == 1.5 {
                panels.push(fr);
            }
        }
        let n = panels.len();
        let mut img = image::RgbImage::new((CROP * n) as u32, CROP as u32);
        for (k, p) in panels.iter().enumerate() {
            for (i, c) in p.iter().enumerate() {
                let px = c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                img.put_pixel(
                    (k * CROP + i % CROP) as u32,
                    (i / CROP) as u32,
                    image::Rgb(px),
                );
            }
        }
        img.save(out.join(format!("{name}-iso{iso}.png"))).unwrap();
    }
}
