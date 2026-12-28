// SPDX-License-Identifier: GPL-3.0-or-later
//! Measures `detect` (S15 §3.5): turns each photo by known angles and compares the tilts it finds.
//! Usage: rawflow-level-spike <cache dir> <raw>...   (V=1: the vote of every turn; PGM=1: writes the small pictures)
//!
//! The turn is made in the pixels, with the product's own resample, so the detector never sees the angle. This shows
//! that an answer moves with the photo. It cannot show that the answer is right: a sloping roof taken for a horizon
//! passes. That needs angles set by hand (docs/v2/first-launch.md, test 1c).
mod detect;

use detect::{segments, vote, Gray, Vote};
use rawflow_core::geometry::{self, Geometry};
use rawflow_core::render::{self, Frame32};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

const TURNS: [f64; 9] = [0.0, 1.0, -1.0, 2.5, -2.5, 5.0, -5.0, 8.0, -8.0];
/// Long side of the picture that is turned, and of the one that is measured.
const BIG: usize = 2400;
const SMALL: usize = 1200;

/// The decode upright, lens corrected, `BIG` on the long side, grey, brightness evened out, gamma 1/2.2.
fn prepare(path: &Path) -> Result<Frame32, String> {
    let lin = render::decode(path).map_err(|e| e.to_string())?;
    let mut lum: Vec<f32> = lin
        .px
        .iter()
        .map(|p| (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).max(0.0))
        .collect();
    let mid = lum.len() / 2;
    let median = *lum
        .clone()
        .select_nth_unstable_by(mid, |a, b| a.total_cmp(b))
        .1;
    let gain = 0.18 / median.max(1e-4);
    lum.iter_mut()
        .for_each(|v| *v = (*v * gain).min(1.0).powf(1.0 / 2.2));
    let f = Frame32 {
        px: lum.into_iter().map(|v| [v; 3]).collect(),
        w: lin.w,
        h: lin.h,
    };
    let f = geometry::apply(
        f,
        &Geometry::default(),
        lin.orientation,
        lin.knots.as_deref(),
    );
    Ok(shrink(&f, BIG))
}

/// Area average to `long` on the long side.
fn shrink(f: &Frame32, long: usize) -> Frame32 {
    let k = f.w.max(f.h) as f64 / long as f64;
    if k <= 1.0 {
        return f.clone();
    }
    let (w, h) = ((f.w as f64 / k) as usize, (f.h as f64 / k) as usize);
    // Along x, then along y.
    let taps = |i: usize, n: usize| {
        let (a, b) = (i as f64 * k, ((i + 1) as f64 * k).min(n as f64));
        (a as usize..(b.ceil() as usize).min(n))
            .map(move |j| (j, ((j + 1) as f64).min(b) - (j as f64).max(a)))
    };
    let mut across = vec![0.0f64; w * f.h];
    across.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = taps(x, f.w)
                .map(|(j, t)| t * f64::from(f.px[y * f.w + j][0]))
                .sum::<f64>()
                / k;
        }
    });
    let px = (0..w * h)
        .into_par_iter()
        .map(|i| {
            [(taps(i / w, f.h)
                .map(|(j, t)| t * across[j * w + i % w])
                .sum::<f64>()
                / k) as f32; 3]
        })
        .collect();
    Frame32 { px, w, h }
}

fn cached(dir: &Path, raw: &Path) -> Result<Frame32, String> {
    let file = dir.join(format!(
        "{}.f32",
        raw.file_name().unwrap().to_string_lossy()
    ));
    if let Ok(b) = std::fs::read(&file) {
        let n = |i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let (w, h) = (n(0) as usize, n(1) as usize);
        return Ok(Frame32 {
            px: (0..w * h).map(|i| [n(i + 2); 3]).collect(),
            w,
            h,
        });
    }
    let f = prepare(raw)?;
    let all = [f.w as f32, f.h as f32]
        .into_iter()
        .chain(f.px.iter().map(|p| p[0]));
    std::fs::write(file, all.flat_map(f32::to_le_bytes).collect::<Vec<_>>()).unwrap();
    Ok(f)
}

fn look(f: &Frame32, turn: f64) -> (Frame32, Option<Vote>) {
    let g = Geometry {
        straighten: turn,
        ..Geometry::default()
    };
    let s = shrink(&geometry::apply(f.clone(), &g, 1, None), SMALL);
    let v = vote(&segments(&Gray {
        px: s.px.iter().map(|p| p[0]).collect(),
        w: s.w,
        h: s.h,
    }));
    (s, v)
}

#[derive(Default)]
struct Sum {
    photos: usize,
    levelled_photos: usize,
    turns: usize,
    acts: usize,
    nothing: usize,
    unsure: usize,
    /// Errors against the unturned photo's tilt, of the turns that were acted on; and of all pairs of turned ones.
    off: Vec<f64>,
    pairs: Vec<f64>,
}

impl Sum {
    fn print(&self, name: &str) {
        let share = |v: &[f64], lim: f64| {
            100.0 * v.iter().filter(|e| **e <= lim).count() as f64 / v.len().max(1) as f64
        };
        let line = |v: &[f64]| {
            let beyond = v.iter().filter(|e| **e > 2.0).count();
            format!(
                "n {} within 1° {:.1}% beyond 2° {} ({:.1}%)",
                v.len(),
                share(v, 1.0),
                beyond,
                100.0 - share(v, 2.0)
            )
        };
        println!(
            "{name}: {} photos, {} levelled at least once; {} turns: levels {} ({:.0}%), nothing to do {}, not sure {} ({:.0}%)",
            self.photos, self.levelled_photos, self.turns, self.acts, 100.0 * self.acts as f64 / self.turns.max(1) as f64,
            self.nothing, self.unsure, 100.0 * self.unsure as f64 / self.turns.max(1) as f64
        );
        println!("  against the unturned photo: {}", line(&self.off));
        println!("  between turned ones:        {}", line(&self.pairs));
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("cache dir"));
    let mut files: Vec<PathBuf> = args.map(PathBuf::from).collect();
    files.sort();
    let (v, pgm) = (std::env::var("V").is_ok(), std::env::var("PGM").is_ok());
    let mut sums = [Sum::default(), Sum::default()];
    for (i, file) in files.iter().enumerate() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let f = match cached(&dir, file) {
            Ok(f) => f,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        let got: Vec<(f64, Option<Vote>)> = TURNS
            .par_iter()
            .map(|t| {
                let (s, vote) = look(&f, *t);
                if pgm && *t == 0.0 {
                    let mut b = format!("P5 {} {} 255\n", s.w, s.h).into_bytes();
                    b.extend(s.px.iter().map(|p| (p[0] * 255.0) as u8));
                    std::fs::write(dir.join(format!("{name}.pgm")), b).unwrap();
                }
                (*t, vote)
            })
            .collect();
        // What each says about the photo as it was: its tilt plus the turn it had.
        let tilt = |v: &Option<Vote>| {
            v.filter(|v| v.sure && v.tilt.abs() <= 10.0)
                .map(|v| f64::from(v.tilt))
        };
        let sum = &mut sums[i % 2];
        sum.photos += 1;
        let zero = tilt(&got[0].1);
        let mut turned = vec![];
        let before = sum.acts;
        for (t, vote) in &got[1..] {
            sum.turns += 1;
            match tilt(vote) {
                None => sum.unsure += 1,
                Some(a) if a.abs() < 0.3 => sum.nothing += 1,
                Some(a) => {
                    sum.acts += 1;
                    sum.off.extend(zero.map(|z| (a + t - z).abs()));
                }
            }
            turned.extend(tilt(vote).map(|a| a + t));
        }
        sum.levelled_photos += usize::from(sum.acts > before);
        for (i, a) in turned.iter().enumerate() {
            sum.pairs.extend(turned[..i].iter().map(|b| (a - b).abs()));
        }
        let cells: Vec<String> = got
            .iter()
            .map(|(t, v)| tilt(v).map_or("    ?".into(), |a| format!("{:5.2}", a + t)))
            .collect();
        println!("{} {name:40} {}", i % 2, cells.join(" "));
        if v {
            for (t, v) in &got {
                if let Some(v) = v {
                    println!(
                        "     {t:4} -> {:6.2} fan {:5.1} length {:5.2} n {:3} share {:.2} lead {:5.2} apart {:4.1} {}",
                        f64::from(v.tilt) + t, v.fan, v.length, v.count, v.share, v.lead, v.apart, if v.sure { "sure" } else { "" }
                    );
                }
            }
        }
    }
    println!("turns: {TURNS:?}, each number is the tilt found plus the turn");
    sums[0].print("tuned on (even)");
    sums[1].print("held out (odd)");
}
