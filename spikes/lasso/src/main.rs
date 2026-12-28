// SPDX-License-Identifier: GPL-3.0-or-later
//! Tries `lasso::find` (S15 §3.6) on loose loops round objects in the CC0 samples and draws what it finds.
//! Usage: rawflow-lasso-spike sheet <cache dir> <raw>...      one 1000 px PNG per photo and contact sheets, to choose from
//!        rawflow-lasso-spike run <cache dir> <loops file> <raw dir>
//! A line of the loops file: name, file, then x,y places (0..1 of the decoded frame) the loop goes through.
mod lasso;

use image::{Rgb, RgbImage};
use rawflow_core::render;
use std::path::Path;

/// Long side of the kept decode.
const LONG: usize = 3000;

struct Pic {
    px: Vec<[f32; 3]>,
    w: usize,
    h: usize,
}

/// The decode at its measured auto exposure, `LONG` on the long side.
fn load(cache: &Path, raw: &Path) -> Result<Pic, String> {
    let file = cache.join(format!(
        "{}.rgb",
        raw.file_name().unwrap().to_string_lossy()
    ));
    if let Ok(b) = std::fs::read(&file) {
        let n = |i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let (w, h) = (n(0) as usize, n(1) as usize);
        let px = (0..w * h)
            .map(|i| [n(i * 3 + 2), n(i * 3 + 3), n(i * 3 + 4)])
            .collect();
        return Ok(Pic { px, w, h });
    }
    let lin = render::decode(raw).map_err(|e| e.to_string())?;
    let gain = render::auto_exposure_ev(&lin.px).exp2();
    let p = Pic {
        px: lin.px,
        w: lin.w,
        h: lin.h,
    };
    let p = shrink(&p, LONG, gain);
    let all = [p.w as f32, p.h as f32]
        .into_iter()
        .chain(p.px.iter().flatten().copied());
    std::fs::write(file, all.flat_map(f32::to_le_bytes).collect::<Vec<_>>()).unwrap();
    Ok(p)
}

fn shrink(p: &Pic, long: usize, gain: f32) -> Pic {
    let l = p.w.max(p.h);
    let n = long.min(l);
    let (w, h) = (p.w * n / l, p.h * n / l);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut s, mut c) = ([0f32; 3], 0f32);
            for yy in y * p.h / h..(y + 1) * p.h / h {
                for q in &p.px[yy * p.w + x * p.w / w..yy * p.w + (x + 1) * p.w / w] {
                    for k in 0..3 {
                        s[k] += q[k].max(0.0);
                    }
                    c += 1.0;
                }
            }
            s.map(|v| v * gain / c)
        })
        .collect();
    Pic { px, w, h }
}

fn png(p: &Pic) -> RgbImage {
    RgbImage::from_fn(p.w as u32, p.h as u32, |x, y| {
        Rgb(p.px[y as usize * p.w + x as usize]
            .map(|v| (render::srgb_encode(v.clamp(0.0, 1.0)) * 255.0) as u8))
    })
}

fn sheet(cache: &Path, raws: &[String]) {
    let mut cells = Vec::new();
    for r in raws {
        match load(cache, Path::new(r)) {
            Ok(p) => {
                png(&shrink(&p, 1000, 1.0))
                    .save(cache.join(format!(
                        "{}.png",
                        Path::new(r).file_name().unwrap().to_string_lossy()
                    )))
                    .unwrap();
                println!("{} {} {}x{}", cells.len(), r, p.w, p.h);
                cells.push(png(&shrink(&p, 330, 1.0)));
            }
            Err(e) => println!("- {r}: {e}"),
        }
    }
    for (n, c) in cells.chunks(9).enumerate() {
        let mut out = RgbImage::new(1000, 1000);
        for (i, t) in c.iter().enumerate() {
            image::imageops::replace(&mut out, t, (i % 3 * 333) as i64, (i / 3 * 333) as i64);
        }
        out.save(cache.join(format!("sheet{n}.png"))).unwrap();
    }
}

/// A closed smooth line through `at` with a hand's wobble of about 1 % of its size.
fn drawn(at: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = at.len();
    let size =
        at.iter().map(|p| p[0]).fold(0.0, f64::max) - at.iter().map(|p| p[0]).fold(1.0, f64::min);
    (0..n * 12)
        .map(|i| {
            let (k, t) = (i / 12, (i % 12) as f64 / 12.0);
            let p = |j: usize| at[(k + n + j - 1) % n];
            let w = i as f64;
            let shake = [
                (w * 0.9).sin() + (w * 0.37).cos(),
                (w * 0.71).cos() + (w * 0.29).sin(),
            ];
            [0, 1].map(|a| {
                let (p0, p1, p2, p3) = (p(0)[a], p(1)[a], p(2)[a], p(3)[a]);
                let v = 0.5
                    * (2.0 * p1
                        + (p2 - p0) * t
                        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
                        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t);
                (v + shake[a] * 0.005 * size).clamp(0.0, 1.0)
            })
        })
        .collect()
}

/// The photo round the line, 500 px, dimmed outside `found`; the drawn line yellow, the found one red.
fn overlay(p: &Pic, line: &[[f64; 2]], found: &[[f64; 2]]) -> RgbImage {
    let (fw, fh) = (p.w as f64, p.h as f64);
    let r = |a: usize, n: f64| {
        let v = || line.iter().map(move |q| q[a] * n);
        let (a, b) = (v().fold(f64::MAX, f64::min), v().fold(f64::MIN, f64::max));
        let pad = 0.1 * (b - a);
        ((a - pad).max(0.0) as usize, (b + pad).min(n) as usize)
    };
    let ((x0, x1), (y0, y1)) = (r(0, fw), r(1, fh));
    let crop = Pic {
        px: (y0..y1)
            .flat_map(|y| p.px[y * p.w + x0..y * p.w + x1].to_vec())
            .collect(),
        w: x1 - x0,
        h: y1 - y0,
    };
    let k = 500.0 / (x1 - x0).max(y1 - y0) as f64;
    let small = png(&if k < 1.0 {
        shrink(&crop, 500, 1.0)
    } else {
        crop
    });
    let (w, h) = (
        (((x1 - x0) as f64 * k) as u32).min(500),
        (((y1 - y0) as f64 * k) as u32).min(500),
    );
    let mut out = image::imageops::resize(&small, w, h, image::imageops::FilterType::Triangle);
    let place = |q: &[f64; 2]| [(q[0] * fw - x0 as f64) * k, (q[1] * fh - y0 as f64) * k];
    let poly: Vec<_> = found.iter().map(place).collect();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut on = false;
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                if (a[1] <= fy) != (b[1] <= fy)
                    && a[0] + (fy - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > fx
                {
                    on = !on;
                }
            }
            if !on {
                let c = &mut out.get_pixel_mut(x, y).0;
                *c = [c[0] / 3, c[1] / 3, c[2] / 3 + 40];
            }
        }
    }
    for (l, c) in [(line, [255, 230, 0]), (found, [255, 0, 60])] {
        for i in 0..l.len() {
            let (a, b) = (place(&l[i]), place(&l[(i + 1) % l.len()]));
            let n = (a[0] - b[0]).hypot(a[1] - b[1]).ceil().max(1.0) as usize;
            for s in 0..n {
                let t = s as f64 / n as f64;
                let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                if x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 {
                    out.put_pixel(x as u32, y as u32, Rgb(c));
                }
            }
        }
    }
    out
}

fn run(cache: &Path, loops: &str, raws: &Path) {
    let mut tiles = Vec::new();
    for l in std::fs::read_to_string(loops)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let mut words = l.split_whitespace();
        let (name, file) = (words.next().unwrap(), words.next().unwrap());
        let p = load(cache, &raws.join(file)).unwrap();
        // Places are in units of 1/330 of the photo's width, as read off the contact sheet.
        let (ux, uy) = (1.0 / 330.0, p.w as f64 / 330.0 / p.h as f64);
        let at: Vec<[f64; 2]> = words
            .map(|w| {
                let (x, y) = w.split_once(',').unwrap();
                [
                    x.parse::<f64>().unwrap() * ux,
                    y.parse::<f64>().unwrap() * uy,
                ]
            })
            .collect();
        let line = drawn(&at);
        let mut ms = Vec::new();
        let mut found = None;
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let piece = lasso::Piece::cut(&p.px, (p.w, p.h), 1.0, &line);
            found = piece.as_ref().and_then(lasso::find);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        let (note, poly) = match &found {
            Some(f) => (
                format!(
                    "share {:.2} step {:.1} points {}",
                    f.share,
                    f.step,
                    f.line.len()
                ),
                f.line
                    .iter()
                    .map(|q| [q[0] / p.w as f64, q[1] / p.h as f64])
                    .collect(),
            ),
            None => ("nothing found".to_string(), Vec::new()),
        };
        println!(
            "{} {name}: {:.0} / {:.0} ms, {note}",
            tiles.len(),
            ms[0],
            ms[ms.len() / 2]
        );
        tiles.push(overlay(&p, &line, &poly));
    }
    let stem = Path::new(loops).file_stem().unwrap().to_string_lossy();
    for (n, c) in tiles.chunks(4).enumerate() {
        let mut out = RgbImage::new(1000, 1000);
        for (i, t) in c.iter().enumerate() {
            image::imageops::replace(&mut out, t, (i % 2 * 500) as i64, (i / 2 * 500) as i64);
        }
        out.save(cache.join(format!("{stem}{n}.png"))).unwrap();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cache = Path::new(&a[1]);
    match a[0].as_str() {
        "sheet" => sheet(cache, &a[2..]),
        "run" => run(cache, &a[2], Path::new(&a[3])),
        _ => panic!("sheet or run"),
    }
}
