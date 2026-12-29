// SPDX-License-Identifier: GPL-3.0-or-later
//! The smart lasso (S15 §3.6): pulls a line drawn loosely round something in to its edge, by colour and edges alone.
//!
//! What lies outside the line is background. Colours there and inside are each summed up as a few blobs of colour and
//! place, every cell is priced as one or the other, and the cheapest smooth outline that prefers to run along edges is
//! kept (total variation, solved with the primal-dual steps of Chambolle and Pock 2011). Then the blobs are made again
//! from that answer. Nothing is learned and nothing is random.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use rayon::prelude::*;

/// Cells on the long side of the piece of photo that is searched, a multiple of `STEP`.
const LONG: usize = 384;
/// The blobs are found on cells this much larger.
const STEP: usize = 3;
/// Blobs per side, and how often they are made again.
const BLOBS: usize = 16;
const ROUNDS: usize = 5;
/// What a turn of the outline costs against the colours.
const SMOOTH: f32 = 11.0;
/// How much an edge weighs: the colour step (OKLab × 100) at which following it costs a third.
const EDGE: f32 = 6.0;
/// The most one cell can speak for or against.
const CAP: f32 = 4.0;

/// The part of a photo round a drawn line, small enough to search. Holds its own pixels.
pub struct Piece {
    lab: Vec<[f32; 3]>,
    w: usize,
    h: usize,
    /// Where the piece starts in the photo and how large a cell is, in photo pixels.
    at: [f32; 2],
    cell: [f32; 2],
    /// The line, in cells.
    line: Vec<[f32; 2]>,
    /// The photo's far edges, in cells.
    end: [f32; 2],
}

fn oklab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c;
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b)
        .max(0.0)
        .cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b)
        .max(0.0)
        .cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b)
        .max(0.0)
        .cbrt();
    [
        100.0 * (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s),
        // Colour tells objects apart better than brightness, which light and shade change.
        200.0 * (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s),
        200.0 * (0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s),
    ]
}

impl Piece {
    /// The piece of `px` (`w × h`, scene-linear, × `gain`) round `line`, places as 0..1 of the photo. `None` when the
    /// line is too small to hold anything.
    pub fn cut(
        px: &[[f32; 3]],
        (w, h): (usize, usize),
        gain: f32,
        line: &[[f64; 2]],
    ) -> Option<Piece> {
        let (fw, fh) = (w as f64, h as f64);
        let range = |i: usize, n: f64| {
            let v = || line.iter().filter_map(move |p| p.get(i)).map(|v| v * n);
            let (a, b) = (v().fold(f64::MAX, f64::min), v().fold(f64::MIN, f64::max));
            // Room round the line, to see what the background looks like.
            let pad = (0.15 * (b - a)).max(4.0);
            (
                (a - pad).max(0.0).floor() as usize,
                (b + pad).min(n).ceil() as usize,
                b - a,
            )
        };
        let ((x0, x1, dx), (y0, y1, dy)) = (range(0, fw), range(1, fh));
        if line.len() < 3 || dx < 12.0 || dy < 12.0 || x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (pw, ph) = (x1 - x0, y1 - y0);
        let shrink = (pw.max(ph) as f64 / LONG as f64).max(1.0);
        let side = |n: usize| ((n as f64 / shrink) as usize / STEP * STEP).max(STEP);
        let (cw, ch) = (side(pw), side(ph));
        let lab = (0..cw * ch)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % cw, i / cw);
                let (mut sum, mut n) = ([0f32; 3], 0f32);
                for yy in y0 + y * ph / ch..y0 + (y + 1) * ph / ch {
                    let row = yy * w + x0;
                    for c in px
                        .get(row + x * pw / cw..row + (x + 1) * pw / cw)
                        .unwrap_or_default()
                    {
                        for (s, v) in sum.iter_mut().zip(c) {
                            // Clipped as on screen, or one bright light would be the only colour in its cell.
                            *s += (v * gain).clamp(0.0, 1.0);
                        }
                        n += 1.0;
                    }
                }
                oklab(sum.map(|s| s / n.max(1.0)))
            })
            .collect();
        let cell = [pw as f32 / cw as f32, ph as f32 / ch as f32];
        let at = [x0 as f32, y0 as f32];
        let line = line
            .iter()
            .map(|[x, y]| {
                [
                    ((x * fw) as f32 - at[0]) / cell[0],
                    ((y * fh) as f32 - at[1]) / cell[1],
                ]
            })
            .collect();
        let end = [(fw as f32 - at[0]) / cell[0], (fh as f32 - at[1]) / cell[1]];
        Some(Piece {
            lab,
            w: cw,
            h: ch,
            at,
            cell,
            line,
            end,
        })
    }

    /// Averages of `STEP × STEP` cells.
    fn coarse(&self) -> Piece {
        let (w, h) = (self.w / STEP, self.h / STEP);
        let lab = (0..w * h)
            .map(|i| {
                let mut sum = [0f32; 3];
                for y in 0..STEP {
                    let from = ((i / w) * STEP + y) * self.w + (i % w) * STEP;
                    for c in self.lab.get(from..from + STEP).unwrap_or_default() {
                        sum.iter_mut().zip(c).for_each(|(s, v)| *s += v);
                    }
                }
                sum.map(|s| s / (STEP * STEP) as f32)
            })
            .collect();
        let k = STEP as f32;
        Piece {
            lab,
            w,
            h,
            at: self.at,
            cell: self.cell.map(|c| c * k),
            line: self.line.iter().map(|p| p.map(|v| v / k)).collect(),
            end: self.end.map(|v| v / k),
        }
    }

    /// Per cell, how far inside the line its centre is, in cells; below 0 outside.
    fn depth(&self) -> Vec<f32> {
        // Where the line follows the photo's edge the object may go on, so that is no edge of the line.
        let start = [-self.at[0] / self.cell[0], -self.at[1] / self.cell[1]];
        let on = |a: f32, b: f32, at: f32| (a - at).abs() < 0.3 && (b - at).abs() < 0.3;
        let along = |a: &[f32; 2], b: &[f32; 2]| {
            (0..2).any(
                |k| match (a.get(k), b.get(k), start.get(k), self.end.get(k)) {
                    (Some(a), Some(b), Some(s), Some(e)) => on(*a, *b, *s) || on(*a, *b, *e),
                    _ => false,
                },
            )
        };
        let ends = || {
            self.line
                .iter()
                .zip(self.line.iter().cycle().skip(1))
                .map(|(a, b)| (a, b, along(a, b)))
        };
        (0..self.w * self.h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((i % self.w) as f32 + 0.5, (i / self.w) as f32 + 0.5);
                let (mut near, mut turns) = (f32::MAX, 0);
                for ([ax, ay], [bx, by], along) in ends() {
                    let (dx, dy, ex, ey) = (bx - ax, by - ay, x - ax, y - ay);
                    let t = ((ex * dx + ey * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                    if !along {
                        near = near.min((ex - t * dx).powi(2) + (ey - t * dy).powi(2));
                    }
                    if (*ay <= y) != (*by <= y) && (dx * ey - dy * ex > 0.0) == (dy > 0.0) {
                        turns += if dy > 0.0 { 1 } else { -1 };
                    }
                }
                if turns != 0 {
                    near.sqrt()
                } else {
                    -near.sqrt()
                }
            })
            .collect()
    }
}

/// A blob of colour (3) and place (2).
#[derive(Clone, Copy)]
struct Blob {
    mid: [f32; 5],
    /// 1 ÷ variance of the colour, and what being this common is worth.
    sharp: f32,
    common: f32,
}

type Seen = [f32; 5];

fn gap(a: &Seen, b: &Seen) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

/// Squared distance in colour and in place.
fn apart([l, a, b, x, y]: &Seen, m: &Seen) -> (f32, f32) {
    let [ml, ma, mb, mx, my] = m;
    let colour = (l - ml).powi(2) + (a - ma).powi(2) + (b - mb).powi(2);
    (colour, (x - mx).powi(2) + (y - my).powi(2))
}

/// k-means, started at the cells farthest from each other.
fn blobs(cells: &[Seen]) -> Vec<Blob> {
    let Some(first) = cells.get(cells.len() / 2) else {
        return Vec::new();
    };
    let mut mids = vec![*first];
    let mut far: Vec<f32> = cells.iter().map(|c| gap(c, first)).collect();
    while mids.len() < BLOBS {
        let next = far.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
        let Some(c) = next.filter(|n| *n.1 > 1.0).and_then(|n| cells.get(n.0)) else {
            break;
        };
        far.iter_mut()
            .zip(cells)
            .for_each(|(f, x)| *f = f.min(gap(x, c)));
        mids.push(*c);
    }
    let mut out = Vec::new();
    for _ in 0..6 {
        let mut sums = vec![([0f32; 5], 0f32, 0f32); mids.len()];
        for c in cells {
            let near = mids
                .iter()
                .map(|m| gap(c, m))
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some(s) = near.and_then(|n| sums.get_mut(n.0)) {
                s.0.iter_mut().zip(c).for_each(|(s, v)| *s += v);
                s.1 += 1.0;
            }
        }
        sums.retain(|s| s.1 >= 3.0);
        mids = sums.iter().map(|s| s.0.map(|v| v / s.1)).collect();
        for c in cells {
            let near = mids
                .iter()
                .map(|m| gap(c, m))
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = near {
                if let (Some(s), Some(m)) = (sums.get_mut(i), mids.get(i)) {
                    s.2 += apart(c, m).0;
                }
            }
        }
        out = sums
            .iter()
            .zip(&mids)
            .map(|(s, m)| {
                let var = (s.2 / s.1 / 3.0).max(4.0);
                let common = 1.5 * var.ln() - (s.1 / cells.len() as f32).ln();
                Blob {
                    mid: *m,
                    sharp: 1.0 / var,
                    common,
                }
            })
            .collect();
    }
    out
}

/// What it costs to call this cell one of `blobs`.
fn price(c: &Seen, blobs: &[Blob]) -> f32 {
    let (far, cap) = (2.5, 5.0);
    let one = |b: &Blob| {
        let (colour, place) = apart(c, &b.mid);
        0.5 * colour * b.sharp + b.common + (far * place / 625.0).min(cap)
    };
    blobs.iter().map(one).fold(60.0, f32::min)
}

/// The outline of 0..1 values `u` that costs least: `for_out` per cell that is in, plus its length × `dear`.
fn smooth(u: &mut Vec<f32>, w: usize, for_out: &[f32], dear: &[[f32; 2]], steps: usize) {
    let mut bar = u.clone();
    let mut p = vec![[0f32; 2]; u.len()];
    let t = 0.35;
    for _ in 0..steps {
        p.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let here = bar.get(y * w..).unwrap_or_default();
            let below = bar.get((y + 1) * w..).unwrap_or_default();
            let limit = dear.get(y * w..).unwrap_or_default();
            for (x, (p, g)) in row.iter_mut().zip(limit).enumerate() {
                let v = here.get(x).copied().unwrap_or(0.0);
                let right = if x + 1 < w {
                    here.get(x + 1).copied().unwrap_or(v)
                } else {
                    v
                };
                let down = below.get(x).copied().unwrap_or(v);
                let q = [
                    (p[0] + t * (right - v)) / g[0],
                    (p[1] + t * (down - v)) / g[1],
                ];
                let long = (q[0] * q[0] + q[1] * q[1]).sqrt().max(1.0);
                *p = [q[0] / long * g[0], q[1] / long * g[1]];
            }
        });
        u.par_chunks_mut(w)
            .zip(bar.par_chunks_mut(w))
            .enumerate()
            .for_each(|(y, (us, bars))| {
                let here = p.get(y * w..).unwrap_or_default();
                let above = y
                    .checked_sub(1)
                    .and_then(|y| p.get(y * w..))
                    .unwrap_or_default();
                let cost = for_out.get(y * w..).unwrap_or_default();
                let mut left = 0.0;
                for (x, ((u, b), c)) in us.iter_mut().zip(bars).zip(cost).enumerate() {
                    let q = here.get(x).copied().unwrap_or_default();
                    let up = above.get(x).map_or(0.0, |q| q[1]);
                    let new = (*u + t * (q[0] - left + q[1] - up - c)).clamp(0.0, 1.0);
                    *b = 2.0 * new - *u;
                    *u = new;
                    left = q[0];
                }
            });
    }
}

/// How dear a boundary between a cell and its right and lower neighbour is.
fn edges(p: &Piece, scale: f32) -> Vec<[f32; 2]> {
    let at = |x: usize, y: usize| {
        p.lab
            .get(y.min(p.h - 1) * p.w + x.min(p.w - 1))
            .copied()
            .unwrap_or_default()
    };
    (0..p.w * p.h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % p.w, i / p.w);
            let dear = |a: [f32; 3], b: [f32; 3]| {
                let d: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
                scale * (0.05 + 0.95 / (1.0 + 2.0 * d / (EDGE * EDGE)))
            };
            [dear(at(x, y), at(x + 1, y)), dear(at(x, y), at(x, y + 1))]
        })
        .collect()
}

pub struct Found {
    /// The outline, 0..1 of the photo, closed.
    pub line: Vec<[f64; 2]>,
    /// For tuning: share of the drawn area, colour step across the outline.
    pub share: f32,
    pub step: f32,
}

/// The outline of what `p`'s line goes round; `None` when nothing stands out from what is outside the line.
pub fn find(p: &Piece) -> Option<Found> {
    let small = p.coarse();
    let depth = small.depth();
    let area = depth.iter().filter(|d| **d > 0.0).count() as f32;
    // The line may cut a corner of the object: this far outside it is still open.
    let slack = 0.03 * area.sqrt();
    let place = 13.0 / area.sqrt().max(1.0);
    let seen: Vec<Seen> = small
        .lab
        .iter()
        .enumerate()
        .map(|(i, c)| {
            [
                c[0],
                c[1],
                c[2],
                (i % small.w) as f32 * place,
                (i / small.w) as f32 * place,
            ]
        })
        .collect();
    let pick = |want: &dyn Fn(usize, f32) -> bool| -> Vec<Seen> {
        let all = seen.iter().zip(&depth).enumerate();
        all.filter(|(i, (_, d))| want(*i, **d))
            .map(|(_, (c, _))| *c)
            .collect()
    };
    let rim = 0.85 * slack;
    let out = blobs(&pick(&|_, d| d < rim));
    if out.is_empty() || area < 30.0 {
        return None;
    }
    let as_out: Vec<f32> = seen.iter().map(|c| price(c, &out)).collect();
    // Only colours that are rare outside tell what the object looks like. Taking in the others would teach it the sky
    // behind a ship.
    let mut usual: Vec<f32> = as_out
        .iter()
        .zip(&depth)
        .filter(|(_, d)| **d < rim)
        .map(|(v, _)| *v)
        .collect();
    usual.sort_by(f32::total_cmp);
    let usual = *usual.get((usual.len() as f32 * 0.7) as usize)?;
    let odd = |i: usize| as_out.get(i).is_some_and(|v| *v > usual);
    let mut u: Vec<f32> = depth
        .iter()
        .enumerate()
        .map(|(i, d)| if *d > 0.0 && odd(i) { 1.0 } else { 0.0 })
        .collect();
    let closed = |d: f32| if d < -slack { 1000.0 } else { 0.0 };
    let deep = area.sqrt() * 0.5;
    let (near, far, reach) = (2.6, 0.4, 0.4);
    let deepest = depth.iter().copied().fold(1.0, f32::max);
    let (core, from) = (4.0, 0.5);
    let lean = |d: f32| {
        near - (near + far) * (d / deep / reach).clamp(0.0, 1.0)
            - core * ((d / deepest - from) / (1.0 - from)).clamp(0.0, 1.0)
    };
    let dear = edges(&small, SMOOTH);
    let mut inn = Vec::new();
    for _ in 0..ROUNDS {
        let own = pick(&|i, _| odd(i) && u.get(i).is_some_and(|u| *u > 0.5));
        inn = blobs(&own);
        if inn.is_empty() {
            return None;
        }
        let cost: Vec<f32> = seen
            .iter()
            .zip(&as_out)
            .zip(&depth)
            .map(|((c, o), d)| (price(c, &inn) - o).clamp(-CAP, CAP) + lean(*d) + closed(*d))
            .collect();
        smooth(&mut u, small.w, &cost, &dear, 120);
    }
    // The same once more on the fine cells, from the coarse answer.
    let k = STEP as f32;
    let from = |i: usize| ((i / p.w) / STEP) * small.w + (i % p.w) / STEP;
    let mut fine: Vec<f32> = (0..p.w * p.h)
        .map(|i| u.get(from(i)).copied().unwrap_or(0.0))
        .collect();
    let depth = p.depth();
    let cost: Vec<f32> = (0..p.w * p.h)
        .into_par_iter()
        .map(|i| {
            let (c, d) = (
                p.lab.get(i).copied().unwrap_or_default(),
                depth.get(i).copied().unwrap_or(-1.0) / k,
            );
            let c = [
                c[0],
                c[1],
                c[2],
                ((i % p.w) as f32 / k) * place,
                ((i / p.w) as f32 / k) * place,
            ];
            let v = (price(&c, &inn) - price(&c, &out)).clamp(-CAP, CAP) + lean(d) + closed(d);
            v / k
        })
        .collect();
    smooth(&mut fine, p.w, &cost, &edges(p, SMOOTH), 80);
    let kept = largest(&mut fine, p.w)?;
    let line = trace(&fine, p.w, p.h);
    let mut step = 0.0;
    let lab = |x: f32, y: f32| {
        let (x, y) = (
            (x.max(0.0) as usize).min(p.w - 1),
            (y.max(0.0) as usize).min(p.h - 1),
        );
        p.lab.get(y * p.w + x).copied().unwrap_or_default()
    };
    for ([ax, ay], [bx, by]) in line.iter().zip(line.iter().cycle().skip(4)) {
        let (dx, dy) = (bx - ax, by - ay);
        let n = (dx * dx + dy * dy).sqrt().max(1e-3) / 3.0;
        let (mx, my) = ((ax + bx) / 2.0, (ay + by) / 2.0);
        let (a, b) = (lab(mx - dy / n, my + dx / n), lab(mx + dy / n, my - dx / n));
        step += a
            .iter()
            .zip(b)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            .sqrt();
    }
    let drawn = depth.iter().filter(|d| **d > 0.0).count() as f32;
    let (fx, fy) = (p.at[0], p.at[1]);
    Some(Found {
        step: step / line.len().max(1) as f32,
        share: kept as f32 / drawn,
        line: line
            .iter()
            .map(|[x, y]| [f64::from(fx + x * p.cell[0]), f64::from(fy + y * p.cell[1])])
            .collect(),
    })
}

/// Keeps the largest piece of `u` above one half, without its holes; returns its cells.
fn largest(u: &mut [f32], w: usize) -> Option<usize> {
    let h = u.len() / w;
    let mut name = vec![0u32; u.len()];
    let mut sizes = vec![(0usize, false)];
    for i in 0..u.len() {
        if name.get(i) != Some(&0) {
            continue;
        }
        let on = u.get(i).is_some_and(|v| *v > 0.5);
        let id = sizes.len() as u32;
        let (mut size, mut open) = (0, vec![i]);
        if let Some(n) = name.get_mut(i) {
            *n = id;
        }
        let mut edge = false;
        while let Some(j) = open.pop() {
            size += 1;
            let (x, y) = (j % w, j / w);
            edge |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            for (ok, n) in [
                (x > 0, j.wrapping_sub(1)),
                (x + 1 < w, j + 1),
                (y > 0, j.wrapping_sub(w)),
                (y + 1 < h, j + w),
            ] {
                if ok && name.get(n) == Some(&0) && u.get(n).is_some_and(|v| (*v > 0.5) == on) {
                    if let Some(n) = name.get_mut(n) {
                        *n = id;
                    }
                    open.push(n);
                }
            }
        }
        sizes.push((if on { size } else { 0 }, !on && !edge));
    }
    let (best, size) = sizes
        .iter()
        .map(|s| s.0)
        .enumerate()
        .max_by_key(|s| s.1)
        .filter(|s| s.1 > 0)?;
    for (v, n) in u.iter_mut().zip(&name) {
        *v = if *n as usize == best {
            v.max(0.51)
        } else if sizes.get(*n as usize).is_some_and(|s| s.1) {
            1.0
        } else {
            v.min(0.49)
        };
    }
    Some(size)
}

/// The line round the one piece of `u` above one half, in cells, inside on its right.
fn trace(u: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
    let get = |x: i32, y: i32| {
        let on = x >= 0 && y >= 0 && x < w as i32 && y < h as i32;
        on.then(|| u.get(y as usize * w + x as usize).copied())
            .flatten()
    };
    let inside = |x: i32, y: i32| get(x, y).is_some_and(|v| v > 0.5);
    let Some(first) = u.iter().position(|v| *v > 0.5) else {
        return Vec::new();
    };
    // Along the cell borders: at corner (x, y), heading `d` (right, down, left, up).
    let start = ((first % w) as i32, (first / w) as i32, 0usize);
    let (mut x, mut y, mut d) = start;
    let mut out = Vec::new();
    for _ in 0..4 * u.len() {
        // The cells right and left of the next border.
        let (r, l) = match d {
            0 => ((x, y), (x, y - 1)),
            1 => ((x - 1, y), (x, y)),
            2 => ((x - 1, y - 1), (x - 1, y)),
            _ => ((x, y - 1), (x - 1, y - 1)),
        };
        if !inside(r.0, r.1) {
            d = (d + 1) % 4;
            continue;
        }
        if inside(l.0, l.1) {
            d = (d + 3) % 4;
            continue;
        }
        let v = get(r.0, r.1).unwrap_or(1.0);
        // Off the piece is off the photo: the line lies on its edge.
        let t = get(l.0, l.1).map_or(0.5, |o| (v - 0.5) / (v - o).max(1e-6));
        let mid = |a: i32, b: i32| a as f32 + 0.5 + (b - a) as f32 * t;
        out.push([mid(r.0, l.0), mid(r.1, l.1)]);
        (x, y) = match d {
            0 => (x + 1, y),
            1 => (x, y + 1),
            2 => (x - 1, y),
            _ => (x, y - 1),
        };
        if (x, y) == (start.0, start.1) {
            break;
        }
    }
    out
}
