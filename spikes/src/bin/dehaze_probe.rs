// SPDX-License-Identifier: GPL-3.0-or-later
//! Dehaze probe: three candidate dehaze filters on real hazy RAWs, for the owner to judge by eye.
//! Usage: dehaze_probe <out dir> <raw>...  (SCORE=1: only rank the files by haze)
//!
//! Haze model (Koschmieder, as in He et al. 2009): I = J·t + A·(1 − t), A the airlight colour, t the
//! transmission. Removing it: J = (I − A·(1 − t)) / t. Everything runs on the scene-linear decode
//! (before exposure), box-averaged by 8 so a panel is the whole frame. rawflow's own formulas:
//! - A: the mean colour of the 0.1% of pixels whose min-filtered dark channel is highest.
//! - d(x) = min over channels of I/A (the per-pixel dark channel).
//! - global: one t for the frame, from the 2nd percentile of d (the veil every pixel has).
//! - local: min-filter d (radius R/4), box blur (radius R), t = 1 − 0.95·s·D.
//! - guided: the local D refined by a guided filter on luma (radius R, eps 1e-3), so t follows edges.
//!   R = min(w, h)/40.
use rawflow_core::look::Params;
use rawflow_core::render::{self, WbPreset};
use std::path::Path;

const K: usize = 8;

fn luma(c: &[f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn shrink(px: &[[f32; 3]], w: usize, h: usize) -> (Vec<[f32; 3]>, usize, usize) {
    let (sw, sh) = (w / K, h / K);
    let mut out = vec![[0f32; 3]; sw * sh];
    for (j, row) in out.chunks_mut(sw).enumerate() {
        for (i, o) in row.iter_mut().enumerate() {
            let mut s = [0f32; 3];
            for y in j * K..(j + 1) * K {
                for x in i * K..(i + 1) * K {
                    let p = px[y * w + x];
                    for c in 0..3 {
                        s[c] += p[c].max(0.0);
                    }
                }
            }
            *o = s.map(|v| v / (K * K) as f32);
        }
    }
    (out, sw, sh)
}

/// Separable running filter (min or mean) of radius r, edges clamped.
fn filt(src: &[f32], w: usize, h: usize, r: usize, min: bool) -> Vec<f32> {
    let pass = |s: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut o = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
                let row = &s[y * w + a..=y * w + b];
                o[y * w + x] = if min {
                    row.iter().copied().fold(f32::MAX, f32::min)
                } else {
                    row.iter().sum::<f32>() / row.len() as f32
                };
            }
        }
        o
    };
    let t = |s: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut o = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                o[x * h + y] = s[y * w + x];
            }
        }
        o
    };
    let a = pass(src, w, h);
    let b = pass(&t(&a, w, h), h, w);
    t(&b, h, w)
}

fn pct(v: &[f32], q: f32) -> f32 {
    let mut s = v.to_vec();
    let n = ((s.len() - 1) as f32 * q) as usize;
    *s.select_nth_unstable_by(n, f32::total_cmp).1
}

struct Haze {
    a: [f32; 3],
    d: Vec<f32>,
    r: usize,
}

fn haze(px: &[[f32; 3]], w: usize, h: usize) -> Haze {
    let r = (w.min(h) / 40).max(2);
    let dk: Vec<f32> = px.iter().map(|c| c[0].min(c[1]).min(c[2])).collect();
    let dk = filt(&dk, w, h, (r / 2).max(1), true);
    let thr = pct(&dk, 0.999);
    let (mut a, mut n) = ([0f32; 3], 0f32);
    for (c, &v) in px.iter().zip(&dk) {
        if v >= thr {
            for k in 0..3 {
                a[k] += c[k];
            }
            n += 1.0;
        }
    }
    let a = a.map(|v| (v / n).max(1e-6));
    let d = px
        .iter()
        .map(|c| (c[0] / a[0]).min(c[1] / a[1]).min(c[2] / a[2]).max(0.0))
        .collect();
    Haze { a, d, r }
}

fn tfloor() -> f32 {
    std::env::var("TFLOOR").ok().and_then(|v| v.parse().ok()).unwrap_or(0.1)
}

fn remove(px: &[[f32; 3]], a: [f32; 3], t: &[f32]) -> Vec<[f32; 3]> {
    let lo = tfloor();
    px.iter()
        .zip(t)
        .map(|(c, &t)| {
            let t = t.max(lo);
            [0, 1, 2].map(|k| ((c[k] - a[k] * (1.0 - t)) / t).max(0.0))
        })
        .collect()
}

/// The guided filter's smoothed coefficients (ā, b̄): the output is `ā·guide + b̄` (He et al. 2013).
fn guided_ab(guide: &[f32], p: &[f32], w: usize, h: usize, r: usize, eps: f32) -> (Vec<f32>, Vec<f32>) {
    let m = |v: &[f32]| filt(v, w, h, r, false);
    let (mi, mp) = (m(guide), m(p));
    let ip: Vec<f32> = guide.iter().zip(p).map(|(a, b)| a * b).collect();
    let ii: Vec<f32> = guide.iter().map(|a| a * a).collect();
    let (mip, mii) = (m(&ip), m(&ii));
    let a: Vec<f32> = (0..w * h)
        .map(|i| (mip[i] - mi[i] * mp[i]) / (mii[i] - mi[i] * mi[i] + eps))
        .collect();
    let b: Vec<f32> = (0..w * h).map(|i| mp[i] - a[i] * mi[i]).collect();
    (m(&a), m(&b))
}

/// Bilinear sample of a `w × h` map at map coordinates (x, y), edges clamped.
fn samp(v: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let g = |a: usize, b: usize| v[b * w + a];
    (g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx) * (1.0 - fy) + (g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx) * fy
}

fn guided(guide: &[f32], p: &[f32], w: usize, h: usize, r: usize, eps: f32) -> Vec<f32> {
    let m = |v: &[f32]| filt(v, w, h, r, false);
    let (mi, mp) = (m(guide), m(p));
    let ip: Vec<f32> = guide.iter().zip(p).map(|(a, b)| a * b).collect();
    let ii: Vec<f32> = guide.iter().map(|a| a * a).collect();
    let (mip, mii) = (m(&ip), m(&ii));
    let a: Vec<f32> = (0..w * h)
        .map(|i| (mip[i] - mi[i] * mp[i]) / (mii[i] - mi[i] * mi[i] + eps))
        .collect();
    let b: Vec<f32> = (0..w * h).map(|i| mp[i] - a[i] * mi[i]).collect();
    let (ma, mb) = (m(&a), m(&b));
    (0..w * h).map(|i| ma[i] * guide[i] + mb[i]).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let score_only = std::env::var_os("SCORE").is_some();
    let out = Path::new(&args[0]);
    std::fs::create_dir_all(out).unwrap();
    if score_only {
        println!("| file | haze (median d) | 2nd pct d | A |\n|---|---|---|---|");
    } else {
        println!("| file | variant | contrast top ⅓ | contrast bottom ⅓ | luma < 0.02 | mean chroma | mean luma |\n|---|---|---|---|---|---|---|");
    }
    for a in &args[1..] {
        let f = Path::new(a);
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let lin = render::decode(f, WbPreset::default()).unwrap();
        let ev = render::auto_exposure_ev(&lin.px);
        if std::env::var_os("TIME").is_some() {
            // Core timings, three runs each: the map on the full decode, and the full develop with and without
            // dehaze (map given, so the difference is the per-pixel step).
            let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
            let mut map_ms = Vec::new();
            let mut map = None;
            for _ in 0..3 {
                let t = std::time::Instant::now();
                map = render::haze_map(&lin.px, lin.w, lin.h);
                map_ms.push(ms(t));
            }
            let map = map.map(std::sync::Arc::new);
            let full = (lin.w as u32, lin.h as u32);
            let dev = |p: &Params| {
                let mut c = lin.px.clone();
                let t = std::time::Instant::now();
                let _ = render::develop_region(&mut c, lin.w, lin.h, (0, 0), full, ev, p, None, 0, None, 1.0, true);
                ms(t)
            };
            let off: Vec<f64> = (0..3).map(|_| dev(&Params::default())).collect();
            let on_p = Params { dehaze: 50.0, haze: map.clone(), ..Params::default() };
            let on: Vec<f64> = (0..3).map(|_| dev(&on_p)).collect();
            let f = |v: &[f64]| v.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(" / ");
            let m = map.as_ref().map_or((0, 0), |m| (m.w, m.h));
            println!(
                "| {name} | {}×{} | {}×{} | {} | {} | {} |",
                lin.w, lin.h, m.0, m.1, f(&map_ms), f(&off), f(&on)
            );
            continue;
        }
        let (px, w, h) = shrink(&lin.px, lin.w, lin.h);
        let hz = haze(&px, w, h);
        if let Ok(c) = std::env::var("CROP") {
            // Full resolution around (fx, fy): 1000×700 output, A from the whole frame (above), R of the full frame.
            let v: Vec<f32> = c.split(',').map(|x| x.parse().unwrap()).collect();
            let (fw, fh) = (lin.w, lin.h);
            let r = (fw.min(fh) / 40).max(2);
            let (cw, ch, m) = (1000usize, 700usize, 2 * r + 10);
            let (x0, y0) = (((v[0] * fw as f32) as usize).clamp(m, fw - cw - m), ((v[1] * fh as f32) as usize).clamp(m, fh - ch - m));
            let (gw, gh) = (cw + 2 * m, ch + 2 * m);
            let g: Vec<[f32; 3]> = (0..gh)
                .flat_map(|j| lin.px[(y0 - m + j) * fw + x0 - m..][..gw].iter().map(|c| c.map(|x| x.max(0.0))))
                .collect();
            let a = hz.a;
            let d: Vec<f32> = g.iter().map(|c| (c[0] / a[0]).min(c[1] / a[1]).min(c[2] / a[2]).max(0.0)).collect();
            let lum: Vec<f32> = g.iter().map(|c| luma(c) / luma(&a)).collect();
            let ld = filt(&filt(&d, gw, gh, (r / 4).max(1), true), gw, gh, r, false);
            let gd = guided(&lum, &ld, gw, gh, r, 1e-3);
            let crop = |v: &[[f32; 3]]| -> Vec<[f32; 3]> {
                (0..ch).flat_map(|j| v[(m + j) * gw + m..][..cw].to_vec()).collect()
            };
            let devc = |v: Vec<[f32; 3]>| {
                let mut c = crop(&v);
                render::develop_region(&mut c, cw, ch, (x0 as u32, y0 as u32), (fw as u32, fh as u32), ev, &Params::default(), None, 0, None, 1.0, true).px
            };
            // Fast: coefficients on the 1/8 map (whole frame), applied with the full-res luma guide.
            let (sw, sh) = (w, h);
            let lum_s: Vec<f32> = px.iter().map(|c| luma(c) / luma(&a)).collect();
            let rs = hz.r;
            let ld_s = filt(&filt(&hz.d, sw, sh, (rs / 4).max(1), true), sw, sh, rs, false);
            let (ab, bb) = guided_ab(&lum_s, &ld_s, sw, sh, rs, 1e-3);
            let fd: Vec<f32> = (0..gh * gw)
                .map(|i| {
                    let (x, y) = ((x0 - m + i % gw) as f32, (y0 - m + i / gw) as f32);
                    let (u, v) = ((x + 0.5) / K as f32 - 0.5, (y + 0.5) / K as f32 - 0.5);
                    samp(&ab, sw, sh, u, v) * lum[i] + samp(&bb, sw, sh, u, v)
                })
                .collect();
            let inner = |v: &[f32]| -> Vec<f32> { (0..ch).flat_map(|j| v[(m + j) * gw + m..][..cw].to_vec()).collect() };
            let (gi, fi) = (inner(&gd), inner(&fd));
            let dmax = gi.iter().zip(&fi).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            let dmean = gi.iter().zip(&fi).map(|(a, b)| (a - b).abs()).sum::<f32>() / gi.len() as f32;
            println!("{name}: fast vs full-res guided D: max {dmax:.4}, mean {dmean:.4}");
            let mut panels = vec![devc(g.clone())];
            for s in [0.5f32, 1.0] {
                let t: Vec<f32> = ld.iter().map(|d| 1.0 - 0.95 * s * d).collect();
                panels.push(devc(remove(&g, a, &t)));
                let t: Vec<f32> = gd.iter().map(|d| 1.0 - 0.95 * s * d.clamp(0.0, 1.0)).collect();
                panels.push(devc(remove(&g, a, &t)));
                let t: Vec<f32> = fd.iter().map(|d| 1.0 - 0.95 * s * d.clamp(0.0, 1.0)).collect();
                panels.push(devc(remove(&g, a, &t)));
            }
            // Sky noise: RMS of display luma minus its 3×3 mean over the top 120 rows.
            for (k, label) in [(0usize, "none"), (3, "fast 0.5"), (6, "fast 1")] {
                let f = &panels[k];
                let l = |x: usize, y: usize| luma(&f[y * cw + x]);
                let mut s2 = 0f32;
                let mut n = 0f32;
                for y in 1..120 {
                    for x in 1..cw - 1 {
                        let mut m3 = 0f32;
                        for dy in 0..3 {
                            for dx in 0..3 {
                                m3 += l(x + dx - 1, y + dy - 1);
                            }
                        }
                        s2 += (l(x, y) - m3 / 9.0).powi(2);
                        n += 1.0;
                    }
                }
                let ml = f.iter().map(luma).sum::<f32>() / f.len() as f32;
                println!("{name} floor {}: {label}: top-band noise {:.4}, crop mean luma {ml:.3}", tfloor(), (s2 / n).sqrt());
            }
            // none | local 0.5 | guided 0.5 | fast 0.5 // none | local 1 | guided 1 | fast 1
            let order = [0usize, 1, 2, 3, 0, 4, 5, 6];
            let mut img = image::RgbImage::new((cw * 4) as u32, (ch * 2) as u32);
            for (slot, &k) in order.iter().enumerate() {
                let (ox, oy) = ((slot % 4) * cw, (slot / 4) * ch);
                for (i, c) in panels[k].iter().enumerate() {
                    img.put_pixel((ox + i % cw) as u32, (oy + i / cw) as u32, image::Rgb(c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)));
                }
            }
            img.save(out.join(format!("{name}-crop-floor{}.png", tfloor()))).unwrap();
            println!("{name}: crop at ({x0}, {y0}), R {r}");
            continue;
        }
        if score_only {
            println!(
                "| {name} | {:.3} | {:.3} | {:.4}, {:.4}, {:.4} |",
                pct(&hz.d, 0.5),
                pct(&hz.d, 0.02),
                hz.a[0],
                hz.a[1],
                hz.a[2]
            );
            continue;
        }
        let dev = |mut v: Vec<[f32; 3]>| {
            render::develop_region(
                &mut v,
                w,
                h,
                (0, 0),
                (w as u32, h as u32),
                ev,
                &Params::default(),
                None,
                0,
                None,
                1.0,
                true,
            )
            .px
        };
        let lum: Vec<f32> = px.iter().map(|c| luma(c) / luma(&hz.a)).collect();
        let local_d = {
            let m = filt(&hz.d, w, h, (hz.r / 4).max(1), true);
            filt(&m, w, h, hz.r, false)
        };
        let guided_d = guided(&lum, &local_d, w, h, hz.r, 1e-3);
        let veil = pct(&hz.d, 0.02);
        let mut panels = vec![("none".to_string(), dev(px.clone()))];
        for s in [0.5f32, 1.0] {
            let t: Vec<f32> = vec![1.0 - 0.95 * s * veil; w * h];
            panels.push((format!("global {s}"), dev(remove(&px, hz.a, &t))));
            let t: Vec<f32> = local_d.iter().map(|d| 1.0 - 0.95 * s * d).collect();
            panels.push((format!("local {s}"), dev(remove(&px, hz.a, &t))));
            let t: Vec<f32> = guided_d.iter().map(|d| 1.0 - 0.95 * s * d.clamp(0.0, 1.0)).collect();
            panels.push((format!("guided {s}"), dev(remove(&px, hz.a, &t))));
        }
        for (label, fr) in &panels {
            let third = |a: usize, b: usize| -> f32 {
                let v: Vec<f32> = fr[a * w..b * w].iter().map(luma).collect();
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
            };
            let crushed = fr.iter().filter(|c| luma(c) < 0.02).count() as f32 / fr.len() as f32;
            let chroma = fr
                .iter()
                .map(|c| c.iter().copied().fold(f32::MIN, f32::max) - c.iter().copied().fold(f32::MAX, f32::min))
                .sum::<f32>()
                / fr.len() as f32;
            let ml = fr.iter().map(luma).sum::<f32>() / fr.len() as f32;
            println!(
                "| {name} | {label} | {:.4} | {:.4} | {:.2}% | {chroma:.4} | {ml:.3} |",
                third(0, h / 3),
                third(2 * h / 3, h),
                crushed * 100.0
            );
        }
        // Panels: none, then global/local/guided at 0.5 (row 1) and 1.0 (row 2).
        let (cols, rows) = (4, 2);
        let mut img = image::RgbImage::new((w * cols) as u32, (h * rows) as u32);
        let order = [0usize, 1, 2, 3, 0, 4, 5, 6];
        for (slot, &k) in order.iter().enumerate() {
            let (ox, oy) = ((slot % cols) * w, (slot / cols) * h);
            for (i, c) in panels[k].1.iter().enumerate() {
                img.put_pixel(
                    (ox + i % w) as u32,
                    (oy + i / w) as u32,
                    image::Rgb(c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)),
                );
            }
        }
        img.save(out.join(format!("{name}-dehaze.png"))).unwrap();
    }
}
