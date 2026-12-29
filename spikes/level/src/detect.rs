// SPDX-License-Identifier: GPL-3.0-or-later
//! Straight-line segments and the tilt they agree on. Textbook steps, written from their descriptions: Gaussian
//! gradient, non-maximum suppression with a parabola for the sub-pixel place (Canny 1986), regions of one gradient
//! direction (Burns, Hanson & Riseman 1986), split at the farthest point (Douglas & Peucker 1973), total least squares,
//! then a vote over the tilt (Hough 1962).

/// A picture of one value per pixel, about 0..1.
pub struct Gray {
    pub px: Vec<f32>,
    pub w: usize,
    pub h: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Segment {
    /// Middle, left to right from the picture's centre, in half long sides.
    pub x: f32,
    /// Length in long sides.
    pub len: f32,
    pub upright: bool,
    /// Degrees the photo must turn (`geometry.straighten`) to make it level or upright.
    pub tilt: f32,
}

/// Every number that was tuned.
pub mod tune {
    /// An edge must be this many times the median gradient, and at least `FLOOR` per pixel.
    pub const NOISE: f32 = 4.0;
    pub const FLOOR: f32 = 0.006;
    /// A segment's gradient directions stay within this many degrees of their mean.
    pub const SAME: f32 = 12.0;
    /// Shortest segment, in long sides.
    pub const MIN_LEN: f32 = 0.03;
    /// Farthest a pixel may lie from its line, in pixels.
    pub const BEND: f32 = 1.0;
    /// Segments further off than this are not near level or near upright.
    pub const NEAR: f32 = 14.0;
    /// Segments this close to a tilt support it, degrees.
    pub const AGREE: f32 = 0.6;
    /// Needed to be sure: total length, number of segments, share of all near segments, lead over the next best tilt.
    pub const LENGTH: f32 = 0.1;
    pub const COUNT: usize = 3;
    pub const SHARE: f32 = 0.25;
    pub const LEAD: f32 = 1.3;
    /// Level lines and upright lines must not disagree by more.
    pub const APART: f32 = 1.0;
}

fn blur(g: &Gray, sigma: f32) -> Gray {
    let r = (3.0 * sigma).ceil() as i32;
    let k: Vec<f32> = (-r..=r)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = k.iter().sum();
    let pass = |src: &[f32], dx: i32, dy: i32| -> Vec<f32> {
        let mut out = vec![0.0; src.len()];
        for y in 0..g.h as i32 {
            for x in 0..g.w as i32 {
                let mut v = 0.0;
                for (i, w) in (-r..=r).zip(&k) {
                    let xx = (x + i * dx).clamp(0, g.w as i32 - 1) as usize;
                    let yy = (y + i * dy).clamp(0, g.h as i32 - 1) as usize;
                    v += w * src[yy * g.w + xx];
                }
                out[y as usize * g.w + x as usize] = v / sum;
            }
        }
        out
    };
    let a = pass(&g.px, 1, 0);
    Gray {
        px: pass(&a, 0, 1),
        w: g.w,
        h: g.h,
    }
}

/// The picture's straight segments near level or near upright.
pub fn segments(g: &Gray) -> Vec<Segment> {
    let (w, h) = (g.w, g.h);
    if w < 64 || h < 64 {
        return vec![];
    }
    let long = w.max(h) as f32;
    let b = blur(g, 1.0);
    let at = |x: usize, y: usize| b.px[y * w + x];
    let mut grad = vec![(0.0f32, 0.0f32, 0.0f32); w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = (at(x + 1, y) - at(x - 1, y)) / 2.0;
            let gy = (at(x, y + 1) - at(x, y - 1)) / 2.0;
            grad[y * w + x] = (gx, gy, gx.hypot(gy));
        }
    }
    let mut mags: Vec<f32> = grad.iter().map(|g| g.2).collect();
    let mid = mags.len() / 2;
    let median = *mags.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1;
    let floor = (tune::NOISE * median).max(tune::FLOOR);

    // Edge pixels: a maximum across the edge, placed by a parabola.
    let border = (long * 0.01) as usize + 2;
    let mut edge: Vec<Option<(f32, f32, f32)>> = vec![None; w * h]; // x, y, direction
    let mut order = vec![];
    for y in border..h - border {
        for x in border..w - border {
            let (gx, gy, m) = grad[y * w + x];
            if m < floor {
                continue;
            }
            let flat = gx.abs() > gy.abs(); // an upright edge: compare left and right
            let (lo, hi, t) = if flat {
                (grad[y * w + x - 1].2, grad[y * w + x + 1].2, gy / gx)
            } else {
                (grad[(y - 1) * w + x].2, grad[(y + 1) * w + x].2, gx / gy)
            };
            if t.abs() > (tune::NEAR + tune::SAME).to_radians().tan() || m < lo || m <= hi {
                continue;
            }
            let bend = lo - 2.0 * m + hi;
            let off = if bend < 0.0 {
                0.5 * (lo - hi) / bend
            } else {
                0.0
            };
            let (px, py) = if flat {
                (x as f32 + off, y as f32)
            } else {
                (x as f32, y as f32 + off)
            };
            edge[y * w + x] = Some((px, py, gy.atan2(gx)));
            order.push((m, y * w + x));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

    // Regions of one direction, from the strongest pixel outward.
    let same = tune::SAME.to_radians();
    let mut out = vec![];
    for (_, seed) in order {
        let Some(first) = edge[seed].take() else {
            continue;
        };
        let (mut sx, mut sy) = (first.2.cos(), first.2.sin());
        let mut pts = vec![(first.0, first.1)];
        let mut todo = vec![seed];
        while let Some(i) = todo.pop() {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let j = ((y + dy) * w as i32 + x + dx) as usize; // the border keeps it inside
                    let Some(p) = edge[j] else { continue };
                    let mean = sy.atan2(sx);
                    let mut d = (p.2 - mean).abs();
                    if d > std::f32::consts::PI {
                        d = std::f32::consts::TAU - d;
                    }
                    if d > same {
                        continue;
                    }
                    edge[j] = None;
                    sx += p.2.cos();
                    sy += p.2.sin();
                    pts.push((p.0, p.1));
                    todo.push(j);
                }
            }
        }
        let upright = sx.abs() > sy.abs();
        if upright {
            pts.sort_by(|a, b| a.1.total_cmp(&b.1));
        } else {
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        split(&pts, upright, (w as f32, h as f32), &mut out);
    }
    out
}

/// One line through `pts` (sorted along it), or two halves of it where it bends.
fn split(pts: &[(f32, f32)], upright: bool, (w, h): (f32, f32), out: &mut Vec<Segment>) {
    let long = w.max(h);
    let n = pts.len() as f32;
    if n < tune::MIN_LEN * long * 0.7 {
        return;
    }
    let (mx, my) = pts
        .iter()
        .fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
    let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in pts {
        let (dx, dy) = (x - mx, y - my);
        xx += dx * dx;
        xy += dx * dy;
        yy += dy * dy;
    }
    let dir = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (c, s) = (dir.cos(), dir.sin());
    let (mut far, mut at) = (0.0f32, 0);
    for (i, (x, y)) in pts.iter().enumerate() {
        let d = ((x - mx) * s - (y - my) * c).abs();
        if d > far {
            (far, at) = (d, i);
        }
    }
    if far > tune::BEND {
        // A far end would leave nothing to split off.
        let at = at.clamp(pts.len() / 8 + 1, pts.len() - pts.len() / 8 - 1);
        split(&pts[..at], upright, (w, h), out);
        split(&pts[at..], upright, (w, h), out);
        return;
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let len = (b.0 - a.0).hypot(b.1 - a.1) / long;
    // Turning the photo by +θ turns what is in it by −θ (`geometry::Straighten`).
    let mut tilt = if upright {
        dir.to_degrees() - 90.0
    } else {
        dir.to_degrees()
    };
    while tilt > 90.0 {
        tilt -= 180.0;
    }
    while tilt < -90.0 {
        tilt += 180.0;
    }
    if len < tune::MIN_LEN || tilt.abs() > tune::NEAR || n < 0.7 * len * long {
        return;
    }
    out.push(Segment {
        x: (mx - w / 2.0) / (long / 2.0),
        len,
        upright,
        tilt,
    });
}

/// The tilt the segments agree on and how well.
#[derive(Debug, Clone, Copy)]
pub struct Vote {
    pub tilt: f32,
    /// Degrees per half long side by which upright lines lean towards each other.
    pub fan: f32,
    pub length: f32,
    pub count: usize,
    pub share: f32,
    pub lead: f32,
    pub apart: f32,
    pub sure: bool,
}

/// Best tilt of the lines. Level lines count when they have it; upright ones may also fan out from the middle, as they
/// do when the camera looked up or down.
pub fn vote(segs: &[Segment]) -> Option<Vote> {
    let near = |d: f32| (1.0 - (d / tune::AGREE).powi(2)).max(0.0);
    let fans: Vec<f32> = (-20..=20).map(|i| i as f32 * 0.6).collect();
    let score = |t: f32| -> (f32, f32, f32) {
        let level: f32 = segs
            .iter()
            .filter(|s| !s.upright)
            .map(|s| s.len * near(s.tilt - t))
            .sum();
        let (up, fan) = fans
            .iter()
            .map(|f| {
                let v: f32 = segs
                    .iter()
                    .filter(|s| s.upright)
                    .map(|s| s.len * near(s.tilt - t - f * s.x))
                    .sum();
                (v * (1.0 - 0.01 * f.abs()), *f)
            })
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
        (level, up, fan)
    };
    let steps: Vec<(f32, f32, f32, f32)> = (-120..=120)
        .map(|i| {
            let t = i as f32 * 0.1;
            let (l, u, f) = score(t);
            (t, l, u, f)
        })
        .collect();
    let top = |by: &dyn Fn(&(f32, f32, f32, f32)) -> f32| {
        steps.iter().copied().max_by(|a, b| by(a).total_cmp(&by(b)))
    };
    let best = top(&|s| s.1 + s.2)?;
    if best.1 + best.2 <= 0.0 {
        return None;
    }
    let next = steps
        .iter()
        .filter(|s| (s.0 - best.0).abs() > 1.5)
        .map(|s| s.1 + s.2)
        .fold(0.0, f32::max);
    // Refined on the lines that agree: tilt and fan by weighted least squares.
    let (mut t, mut f) = (best.0, best.3);
    let mut kept = vec![];
    for _ in 0..5 {
        let (mut sw, mut sx, mut sxx, mut sy, mut sxy) = (0.0f32, 0.0f32, 0.05f32, 0.0f32, 0.0f32);
        kept = segs
            .iter()
            .filter(|s| (s.tilt - t - if s.upright { f * s.x } else { 0.0 }).abs() < tune::AGREE)
            .collect();
        for s in &kept {
            let w = s.len * s.len;
            let x = if s.upright { s.x } else { 0.0 };
            sw += w;
            sx += w * x;
            sxx += w * x * x;
            sy += w * s.tilt;
            sxy += w * x * s.tilt;
        }
        let det = sw * sxx - sx * sx;
        if det.abs() < 1e-9 {
            break;
        }
        t = (sy * sxx - sx * sxy) / det;
        f = (sw * sxy - sx * sy) / det;
    }
    let length: f32 = kept.iter().map(|s| s.len).sum();
    let all: f32 = segs.iter().map(|s| s.len).sum();
    let (l, u) = (top(&|s| s.1)?, top(&|s| s.2)?);
    // Only two voices of some weight can disagree.
    let apart = if l.1 > 0.5 && u.2 > 0.5 {
        (l.0 - u.0).abs()
    } else {
        0.0
    };
    let (share, lead) = (length / all, (best.1 + best.2) / next.max(1e-3));
    let sure = length >= tune::LENGTH
        && kept.len() >= tune::COUNT
        && share >= tune::SHARE
        && lead >= tune::LEAD
        && apart <= tune::APART;
    Some(Vote {
        tilt: t,
        fan: f,
        length,
        count: kept.len(),
        share,
        lead,
        apart,
        sure,
    })
}
