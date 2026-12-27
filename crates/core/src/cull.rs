// SPDX-License-Identifier: GPL-3.0-or-later
//! Cull suggestions (SPEC §3e): sharpness where it matters, judged within the burst.
//! Suggestions only; the human flag (`cull set`) is never changed here.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Half-size grey image, upright, perceptual (sqrt of linear). Made from the Bayer mosaic by
/// summing each 2×2 block, so no demosaic is needed (≈ LibRaw `half_size`).
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Grey {
    // proven: callers keep x < w and y < h, and px holds w * h samples (read_raw builds it so).
    #[allow(clippy::indexing_slicing)]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.w + x]
    }
}

/// Facts read from one ARW for culling.
pub struct RawFacts {
    pub grey: Grey,
    /// Seconds (local camera time) from DateTimeOriginal; bursts compare these.
    pub time: Option<i64>,
    /// Focus point, normalised 0..1 in the upright frame; None when the camera says "centre"
    /// in a mode where that means "no specific point" (spikes S7).
    pub focus: Option<(f32, f32)>,
    pub orientation: u16,
}

/// Holds a background decode permit while it reads and decodes (freed before the caller borrows
/// a detector, so no model holder waits for a permit).
pub fn read_raw(arw: &Path) -> Result<RawFacts, String> {
    let _permit = crate::mem::acquire(crate::mem::Class::Background);
    let buf = std::fs::read(arw).map_err(|e| e.to_string())?;
    let focus_raw = focus_location(&buf);
    let src = RawSource::new_from_slice(&buf);
    let dec = rawler::get_decoder(&src).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let md = dec.raw_metadata(&src, &params).map_err(|e| e.to_string())?;
    let orientation = md.exif.orientation.unwrap_or(1);
    let time = md.exif.date_time_original.as_deref().and_then(parse_time);
    let raw = dec
        .raw_image(&src, &params, false)
        .map_err(|e| e.to_string())?;
    let Intermediate::Monochrome(m) = RawDevelop::new_with(&[ProcessingStep::Rescale])
        .develop_intermediate(&raw)
        .map_err(|e| e.to_string())?
    else {
        return Err("not a Bayer raw".into());
    };
    let (mw, mh) = (m.width, m.height);
    let (w, h) = (mw / 2, mh / 2);
    let mut px = vec![0f32; w * h];
    let sample = |i: usize| {
        m.data
            .get(i)
            .copied()
            .ok_or_else(|| "raw image is shorter than its size".to_string())
    };
    for (k, out) in px.iter_mut().enumerate() {
        let (y, x) = (k / w, k % w);
        let i = 2 * y * mw + 2 * x;
        let s = sample(i)? + sample(i + 1)? + sample(i + mw)? + sample(i + mw + 1)?;
        *out = (s * 0.25).max(0.0).sqrt();
    }
    let grey = upright(Grey { w, h, px }, orientation);
    let focus = focus_raw.and_then(|[fw, fh, fx, fy]| {
        if fw == 0 || fh == 0 || (fx * 2 == fw && fy * 2 == fh) {
            return None;
        }
        Some(rotate_norm(
            fx as f32 / fw as f32,
            fy as f32 / fh as f32,
            orientation,
        ))
    });
    Ok(RawFacts {
        grey,
        time,
        focus,
        orientation,
    })
}

/// Normalised point in the stored (sensor) frame → upright frame, for EXIF orientation.
pub fn rotate_norm(u: f32, v: f32, orientation: u16) -> (f32, f32) {
    match orientation {
        3 => (1.0 - u, 1.0 - v),
        6 => (1.0 - v, u), // rotated 90° clockwise
        8 => (v, 1.0 - u),
        _ => (u, v),
    }
}

// proven: read_raw builds g.px as w * h samples; source and destination indices stay below w * h
// (the 6/8 maps send x < w to y < w and y < h to x < h).
#[allow(clippy::indexing_slicing)]
fn upright(g: Grey, orientation: u16) -> Grey {
    let (w, h) = (g.w, g.h);
    match orientation {
        3 => Grey {
            w,
            h,
            px: g.px.into_iter().rev().collect(),
        },
        6 | 8 => {
            let mut px = vec![0f32; w * h];
            for y in 0..h {
                for x in 0..w {
                    // 6: (x,y) → (h-1-y, x); 8: (x,y) → (y, w-1-x). New width = h.
                    let (nx, ny) = if orientation == 6 {
                        (h - 1 - y, x)
                    } else {
                        (y, w - 1 - x)
                    };
                    px[ny * h + nx] = g.px[y * w + x];
                }
            }
            Grey { w: h, h: w, px }
        }
        _ => g,
    }
}

/// "YYYY:MM:DD HH:MM:SS" → seconds since 1970 (as if UTC; only differences matter).
pub fn parse_time(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hh, mm, ss) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Days from civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

// ---------- Sony maker note: FocusLocation (0x2027) ----------

/// `[width, height, x, y]` in sensor pixels from the Sony maker note, if present.
/// Minimal TIFF walk: IFD0 → ExifIFD (0x8769) → MakerNote (0x927C) → tag 0x2027.
/// Sony maker-note offsets are relative to the TIFF start (the file start for ARW).
pub fn focus_location(b: &[u8]) -> Option<[u32; 4]> {
    let t = crate::tiff::Tiff::new(b)?;
    let (ty, count, f) = t.entry(t.sony_makernote()?, 0x2027)?;
    if ty != 3 || count != 4 {
        return None;
    }
    let off = t.u32(f)? as usize; // 8 bytes > 4: stored at an offset
    Some([
        t.u16(off)? as u32,
        t.u16(off + 2)? as u32,
        t.u16(off + 4)? as u32,
        t.u16(off + 6)? as u32,
    ])
}

// ---------- sharpness ----------

/// Edge sharpness on a region of the grey image (normalised coords): on the region's strongest
/// edges, peak fine-scale gradient ÷ gradient after a 5×5 box blur. A crisp step gives ≈2.5, a soft
/// edge → 1. Content-independent, unlike raw high-frequency energy, which ranked smooth sharp
/// skin below noisy dark foliage on the owner's shoot. None if the region is small or edgeless.
// proven: ax >= 3 and bx + 3 < w (likewise y), so every sat/fg index is inside its (rw+1)*(rh+1) or
// fw*fh buffer; edges has at least 12 * 12 entries, so k >= 1 and top, r and r[len/2] are in range.
#[allow(clippy::indexing_slicing)]
pub fn sharpness(g: &Grey, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<f32> {
    let cx = |v: f32| (v.clamp(0.0, 1.0) * (g.w - 1) as f32) as usize;
    let cy = |v: f32| (v.clamp(0.0, 1.0) * (g.h - 1) as f32) as usize;
    let (ax, bx) = (cx(x0).max(3), cx(x1).min(g.w.saturating_sub(4)));
    let (ay, by) = (cy(y0).max(3), cy(y1).min(g.h.saturating_sub(4)));
    if bx < ax + 12 || by < ay + 12 {
        return None;
    }
    // 5×5 box blur of the region plus a 3-pixel margin, via a summed-area table.
    let (rw, rh) = (bx - ax + 7, by - ay + 7);
    let mut sat = vec![0f64; (rw + 1) * (rh + 1)];
    for y in 0..rh {
        let mut row = 0f64;
        for x in 0..rw {
            row += g.at(ax - 3 + x, ay - 3 + y) as f64;
            sat[(y + 1) * (rw + 1) + x + 1] = sat[y * (rw + 1) + x + 1] + row;
        }
    }
    let blur = |x: usize, y: usize| {
        // (x, y) in region coords incl. margin; box [x-2, x+2] × [y-2, y+2]
        let (x0, y0, x1, y1) = (x - 2, y - 2, x + 3, y + 3);
        let s = sat[y1 * (rw + 1) + x1] - sat[y0 * (rw + 1) + x1] - sat[y1 * (rw + 1) + x0]
            + sat[y0 * (rw + 1) + x0];
        (s / 25.0) as f32
    };
    // Fine gradient once per pixel (region + 1 margin), then its 3×3 peak per pixel: a crisp
    // step is 1–2 px wide.
    let (fw, fh) = (bx - ax + 3, by - ay + 3);
    let mut fg = vec![0f32; fw * fh];
    for y in 0..fh {
        for x in 0..fw {
            let (gx, gy) = (ax - 1 + x, ay - 1 + y);
            fg[y * fw + x] =
                (g.at(gx + 1, gy) - g.at(gx - 1, gy)).hypot(g.at(gx, gy + 1) - g.at(gx, gy - 1));
        }
    }
    let mut edges: Vec<(f32, f32)> = Vec::with_capacity((bx - ax + 1) * (by - ay + 1));
    for y in 1..fh - 1 {
        for x in 1..fw - 1 {
            let mut fine = 0f32;
            for yy in y - 1..=y + 1 {
                for xx in x - 1..=x + 1 {
                    fine = fine.max(fg[yy * fw + xx]);
                }
            }
            let (lx, ly) = (x + 2, y + 2); // blur coords: region offset by the 3-px margin
            let coarse =
                (blur(lx + 1, ly) - blur(lx - 1, ly)).hypot(blur(lx, ly + 1) - blur(lx, ly - 1));
            edges.push((coarse, fine));
        }
    }
    let k = (edges.len() / 20).max(20).min(edges.len()); // strongest 5%
    edges.select_nth_unstable_by(k - 1, |a, b| b.0.total_cmp(&a.0));
    let top = &edges[..k];
    let floor = top.iter().map(|e| e.0).fold(f32::MAX, f32::min);
    // ponytail: fixed floor (values are sqrt-encoded 0..1); below it the "edges" are noise.
    if floor < 0.01 {
        return None;
    }
    let mut r: Vec<f32> = top.iter().map(|(c, f)| f / c).collect();
    r.sort_unstable_by(f32::total_cmp);
    Some(r[r.len() / 2])
}

/// Whole-image score: the 90th percentile of tile scores, so one sharp area (what was in focus)
/// is enough and empty sky doesn't drag the score down.
pub fn global_sharpness(g: &Grey) -> Option<f32> {
    const T: usize = 12;
    let mut v: Vec<f32> = (0..T * T)
        .filter_map(|i| {
            let (tx, ty) = ((i % T) as f32 / T as f32, (i / T) as f32 / T as f32);
            sharpness(g, tx, ty, tx + 1.0 / T as f32, ty + 1.0 / T as f32)
        })
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable_by(f32::total_cmp);
    v.get((v.len() * 9 / 10).min(v.len() - 1)).copied()
}

/// Default grid dimensions for [`focus_map`].
pub const FOCUS_MAP_COLS: usize = 16;
pub const FOCUS_MAP_ROWS: usize = 12;
/// Below this no tile counts as in focus: a crisp edge scores about 2.5, a soft one 1.
pub const FOCUS_FLOOR: f32 = 1.5;

/// Tile-by-tile sharpness grid over a photo (row-major, `cols * rows` entries; `0.0` where a tile
/// is too small or edgeless).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FocusMap {
    pub cols: u32,
    pub rows: u32,
    pub scores: Vec<f32>,
    /// Cells scoring at or above this are the in-focus ones. [`focus_map`]: 85 % of the 95th-percentile tile, never
    /// under [`FOCUS_FLOOR`]. [`focus_peaks`]: 1, with every score 0 or 1.
    #[serde(default = "focus_floor")]
    pub sharp: f32,
}

fn focus_floor() -> f32 {
    FOCUS_FLOOR
}

/// Side of a cell of [`focus_peaks`] in pixels.
pub const FOCUS_CELL_PX: usize = 2;

/// Focus peaking, as on a camera: marks the in-focus edges themselves. A cell of [`FOCUS_CELL_PX`] scores 1 when it
/// holds an edge pixel whose crispness (peak fine gradient ÷ gradient after a 5×5 box blur: about 2.5 for a crisp
/// step, 1 for a soft one) is among the photo's crispest: at least 85 % of the 95th-percentile edge pixel, never under
/// 2. Every other cell scores 0, and `sharp` is 1. A photo that is soft everywhere marks nothing.
// ponytail: one f32 per cell in JSON (about 700 KiB for a 1024 px render); send runs if the payload ever matters.
// proven: sat is (w+1)*(h+1) and box() reads x-2..=x+3, y-2..=y+3 with 3 <= x < w-3 (likewise y); fg is w*h and is
// read at x-1..=x+1; ratio is w*h; scores is cols*rows with cols = ceil(w/2), so (x/2, y/2) is inside.
#[allow(clippy::indexing_slicing)]
pub fn focus_peaks(g: &Grey) -> FocusMap {
    let (w, h) = (g.w, g.h);
    let (cols, rows) = (
        w.div_ceil(FOCUS_CELL_PX).max(1),
        h.div_ceil(FOCUS_CELL_PX).max(1),
    );
    let mut scores = vec![0f32; cols * rows];
    let map = |scores| FocusMap {
        cols: cols as u32,
        rows: rows as u32,
        scores,
        sharp: 1.0,
    };
    if w < 8 || h < 8 || g.px.len() < w * h {
        return map(scores);
    }
    let mut sat = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0f64;
        for x in 0..w {
            row += f64::from(g.at(x, y));
            sat[(y + 1) * (w + 1) + x + 1] = sat[y * (w + 1) + x + 1] + row;
        }
    }
    let blur = |x: usize, y: usize| {
        let (x0, y0, x1, y1) = (x - 2, y - 2, x + 3, y + 3);
        let s = sat[y1 * (w + 1) + x1] - sat[y0 * (w + 1) + x1] - sat[y1 * (w + 1) + x0]
            + sat[y0 * (w + 1) + x0];
        (s / 25.0) as f32
    };
    let mut fg = vec![0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            fg[y * w + x] =
                (g.at(x + 1, y) - g.at(x - 1, y)).hypot(g.at(x, y + 1) - g.at(x, y - 1));
        }
    }
    // The crispness of every edge pixel; 0 where there is no edge (the blurred gradient is under the noise floor).
    let mut ratio = vec![0f32; w * h];
    let mut ranked = Vec::new();
    for y in 3..h - 3 {
        for x in 3..w - 3 {
            let coarse = (blur(x + 1, y) - blur(x - 1, y)).hypot(blur(x, y + 1) - blur(x, y - 1));
            if coarse <= 0.02 {
                continue;
            }
            let mut fine = 0f32;
            for yy in y - 1..=y + 1 {
                for xx in x - 1..=x + 1 {
                    fine = fine.max(fg[yy * w + xx]);
                }
            }
            // Only the ridge of the edge is marked, so a line stays a line.
            if fg[y * w + x] >= 0.5 * fine {
                ratio[y * w + x] = fine / coarse;
            }
            ranked.push(fine / coarse);
        }
    }
    if ranked.is_empty() {
        return map(scores);
    }
    let k = (ranked.len() * 95 / 100).min(ranked.len() - 1);
    let (_, top, _) = ranked.select_nth_unstable_by(k, f32::total_cmp);
    let cut = (*top * 0.85).max(2.0);
    for y in 3..h - 3 {
        for x in 3..w - 3 {
            if ratio[y * w + x] >= cut {
                scores[(y / FOCUS_CELL_PX) * cols + x / FOCUS_CELL_PX] = 1.0;
            }
        }
    }
    map(scores)
}

/// Sharpness score for each tile of a `cols × rows` grid over `g`, row-major.
/// Tiles that are too small or below the edge noise floor score `0.0`.
pub fn focus_map(g: &Grey, cols: usize, rows: usize) -> FocusMap {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let mut scores = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let y0 = r as f32 / rows as f32;
        let y1 = (r + 1) as f32 / rows as f32;
        for c in 0..cols {
            let x0 = c as f32 / cols as f32;
            let x1 = (c + 1) as f32 / cols as f32;
            scores.push(sharpness(g, x0, y0, x1, y1).unwrap_or(0.0));
        }
    }
    let mut ranked: Vec<f32> = scores.iter().copied().filter(|&s| s > 0.0).collect();
    ranked.sort_unstable_by(f32::total_cmp);
    let top = ranked
        .get((ranked.len() * 95 / 100).min(ranked.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    FocusMap {
        cols: cols as u32,
        rows: rows as u32,
        scores,
        sharp: (top * 0.85).max(FOCUS_FLOOR),
    }
}

// ---------- bursts ----------

/// 32×32 grey thumbnail of the (upright) preview, for "do these frames look the same?".
pub fn thumb(img: &image::DynamicImage) -> Vec<f32> {
    img.resize_exact(32, 32, image::imageops::FilterType::Triangle)
        .to_luma8()
        .into_raw()
        .into_iter()
        .map(|p| p as f32 / 255.0)
        .collect()
}

/// Normalised cross-correlation of two thumbnails (1 = same picture). Mean difference was
/// tried first: blue-sky frames of different kites looked "the same" (docs/p4-exit-check.md).
pub fn thumb_corr(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1) as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (x - ma, y - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt().max(1e-9)
}

/// Group consecutive frames (in id order) into bursts: close in time and similar-looking.
/// "Burst" includes repeated single shots of the same scene a few seconds apart: the owner's
/// shoot had 7 real 2-frame bursts but ~40 such series. Returns a burst index per frame.
pub fn bursts(
    frames: &[(Option<i64>, Option<&[f32]>)],
    max_gap_s: i64,
    min_corr: f32,
) -> Vec<usize> {
    let mut out = Vec::with_capacity(frames.len());
    let mut b = 0;
    let mut prev: Option<(Option<i64>, Option<&[f32]>)> = None;
    for &(t1, c) in frames {
        if let Some((t0, a)) = prev {
            let same = matches!((t0, t1), (Some(x), Some(y)) if (y - x).abs() <= max_gap_s)
                && matches!((a, c), (Some(a), Some(c)) if thumb_corr(a, c) >= min_corr);
            if !same {
                b += 1;
            }
        }
        out.push(b);
        prev = Some((t1, c));
    }
    out
}

/// What `cull suggest` stores per photo (as JSON in the index).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Suggestion {
    /// `ok`, `best_of_burst`, `softer` (than best of burst), `blurry`, `eyes_closed`.
    pub tag: String,
    /// One line for people: "softer than best of burst by 38% — faces".
    pub reason: String,
    /// Score used for comparison (subject, else focus point, else whole image).
    pub score: Option<f32>,
    /// What `score` measured: `faces`, `animals`, `focus_point`, `whole_image`.
    pub basis: String,
    pub burst: usize,
    pub burst_size: usize,
    /// Fraction softer than the burst's best (0 = the best).
    pub softer_by: Option<f32>,
    pub faces: Vec<FaceNote>,
    pub animals: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceNote {
    /// Normalised box in the upright frame.
    pub bbox: [f32; 4],
    pub main: bool,
    pub sharpness: Option<f32>,
    /// Eye aspect ratio (both eyes, mean); small = closed.
    pub ear: Option<f32>,
    pub eyes_closed: bool,
    pub soft: bool,
}

/// Thresholds, tuned on the owner's 259-photo shoot (docs/p4-exit-check.md).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Tuning {
    /// Faces smaller than this fraction of the frame area are ignored. §3e suggested starting
    /// at 1.5–2%; on the owner's shoot that dropped clear two-person portraits (0.9% each).
    pub min_face_area: f32,
    /// Bursts: max seconds between frames and min thumbnail correlation.
    pub burst_gap_s: i64,
    pub burst_corr: f32,
    /// "Softer than best of burst": this much less detail (score − 1) than the best frame.
    pub softer: f32,
    /// A face with less than this fraction of the sharpest face's detail is listed as soft.
    pub face_soft: f32,
    /// Eye aspect ratio below this = eyes closed.
    pub ear_closed: f32,
    /// Single frames (no burst) below these scores are "likely blurry".
    pub blurry_subject: f32,
    pub blurry_whole: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            min_face_area: 0.004,
            burst_gap_s: 10,
            burst_corr: 0.7,
            softer: 0.35,
            face_soft: 0.5,
            ear_closed: 0.15,
            blurry_subject: 1.45,
            blurry_whole: 1.8,
        }
    }
}

/// Raw measurements for one photo; `decide` turns a shoot's worth into suggestions.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Measure {
    pub id: String,
    pub time: Option<i64>,
    #[serde(skip)]
    pub thumb: Option<Vec<f32>>,
    pub faces: Vec<FaceNote>,
    pub animals: usize,
    /// Main subjects' sharpness (min over main faces; else the largest animal's head).
    pub subject: Option<f32>,
    pub subject_kind: Option<&'static str>,
    pub focus: Option<f32>,
    pub whole: Option<f32>,
}

/// Measure one ARW: half-size grey for sharpness, upright preview for faces/animals/bursts.
/// Faces and animals come from a detector borrowed from `mem::DETECTORS` after the RAW is read
/// (a detector that will not load means sharpness only, as before).
#[cfg(feature = "clip")]
pub fn measure(id: &str, arw: &Path, t: &Tuning) -> Result<Measure, String> {
    let raw = read_raw(arw)?;
    let (_, preview) = crate::auto::read_facts(arw)?;
    let mut m = Measure {
        id: id.into(),
        time: raw.time,
        thumb: preview.as_ref().map(thumb),
        whole: global_sharpness(&raw.grey),
        ..Default::default()
    };
    let g = &raw.grey;
    if let Some((fx, fy)) = raw.focus {
        let r = 0.04; // ±4% of the frame around the AF point
        m.focus = sharpness(g, fx - r, fy - r * 1.5, fx + r, fy + r * 1.5);
    }
    let Some(prev) = preview else {
        return Ok(m);
    };
    // Borrowed after the decode, never around it (lock order: decode permit, then model pool).
    let Ok(mut det) = crate::mem::DETECTORS.get(crate::faces::Detectors::load) else {
        return Ok(m);
    };
    let img = prev.to_rgb8();
    let faces: Vec<_> = det
        .faces(&img)?
        .into_iter()
        .filter(|f| (f.bbox[2] - f.bbox[0]) * (f.bbox[3] - f.bbox[1]) >= t.min_face_area)
        .collect();
    let weight = |b: &[f32; 4]| {
        let (cx, cy) = ((b[0] + b[2]) / 2.0 - 0.5, (b[1] + b[3]) / 2.0 - 0.5);
        (b[2] - b[0]) * (b[3] - b[1]) * (1.0 - (cx * cx + cy * cy).sqrt())
    };
    let top = faces.iter().map(|f| weight(&f.bbox)).fold(0.0, f32::max);
    for f in &faces {
        // Eye band: centred between the eyes, 2× eye distance wide, 1× tall.
        let ((ax, ay), (bx, by)) = (f.eyes[0], f.eyes[1]);
        let (cx, cy) = ((ax + bx) / 2.0, (ay + by) / 2.0);
        let d = ((ax - bx) * g.w as f32).hypot((ay - by) * g.h as f32);
        let (hw, hh) = (d / g.w as f32, 0.5 * d / g.h as f32);
        let s = sharpness(g, cx - hw, cy - hh, cx + hw, cy + hh)
            .or_else(|| sharpness(g, f.bbox[0], f.bbox[1], f.bbox[2], f.bbox[3]));
        let ear = det.ear(&img, f)?;
        m.faces.push(FaceNote {
            bbox: f.bbox,
            main: weight(&f.bbox) >= 0.5 * top,
            sharpness: s,
            ear,
            eyes_closed: ear.is_some_and(|e| e < t.ear_closed),
            soft: false,
        });
    }
    mark_soft_faces(&mut m.faces, t);
    m.subject = m
        .faces
        .iter()
        .filter(|f| f.main)
        .filter_map(|f| f.sharpness)
        .reduce(f32::min);
    if m.subject.is_some() {
        m.subject_kind = Some("faces");
    } else if det.follow_animals()? {
        let animals = det.animals(&img)?;
        m.animals = animals.len();
        // Only an animal the camera focused on: a kite festival is full of animal-shaped
        // inflatables (DSC01484, DSC01501), which are smooth and would read as "blurry".
        let on_focus = |b: &[f32; 4]| {
            raw.focus
                .is_none_or(|(x, y)| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3])
        };
        if let Some(a) = animals.iter().filter(|a| on_focus(&a.bbox)).max_by(|a, b| {
            let ar = |b: &[f32; 4]| (b[2] - b[0]) * (b[3] - b[1]);
            ar(&a.bbox).total_cmp(&ar(&b.bbox))
        }) {
            let b = a.bbox; // head ≈ top 40% of the box (animal eyes come after v1)
            m.subject = sharpness(g, b[0], b[1], b[2], b[1] + 0.4 * (b[3] - b[1]));
            m.subject_kind = m.subject.map(|_| "animals");
        }
    }
    Ok(m)
}

type Score = fn(&Measure) -> Option<f32>;

/// The edge-ratio score has a floor near 1.0 (no detail); compare the detail above it.
fn detail(score: f32) -> f32 {
    (score - 1.0).max(0.0)
}

/// A counted face is soft when its detail is below `face_soft` × the photo's sharpest face.
pub fn mark_soft_faces(faces: &mut [FaceNote], t: &Tuning) {
    let best = faces
        .iter()
        .filter_map(|f| f.sharpness)
        .map(detail)
        .fold(0.0, f32::max);
    for f in faces {
        f.soft = f.sharpness.is_some_and(|s| detail(s) < t.face_soft * best);
    }
}

/// Group into bursts and turn measurements into suggestions (input in shooting order).
// proven: `burst` has one entry per frame (bursts() returns frames.len() values) and i < j <= ms.len().
#[allow(clippy::indexing_slicing)]
pub fn decide(ms: &[Measure], t: &Tuning) -> Vec<Suggestion> {
    let frames: Vec<_> = ms.iter().map(|m| (m.time, m.thumb.as_deref())).collect();
    let burst = bursts(&frames, t.burst_gap_s, t.burst_corr);
    let mut out = Vec::with_capacity(ms.len());
    let mut i = 0;
    while i < ms.len() {
        let j = (i..ms.len())
            .find(|&k| burst[k] != burst[i])
            .unwrap_or(ms.len());
        let group = &ms[i..j];
        // One basis for the whole burst: the most specific one every frame has.
        let bases: [(&str, Score); 3] = [
            ("subject", |m| m.subject),
            ("focus_point", |m| m.focus),
            ("whole_image", |m| m.whole),
        ];
        let (basis, get) = bases
            .iter()
            .find(|(_, f)| group.iter().all(|m| f(m).is_some()))
            .copied()
            .unwrap_or(bases[2]);
        let best = group.iter().filter_map(get).fold(0.0, f32::max);
        for m in group {
            let score = get(m);
            let basis = match basis {
                "subject" => m.subject_kind.unwrap_or("subject"),
                b => b,
            };
            let mut s = Suggestion {
                score,
                basis: basis.into(),
                burst: burst[i],
                burst_size: group.len(),
                faces: m.faces.clone(),
                animals: m.animals,
                tag: "ok".into(),
                ..Default::default()
            };
            let what = match basis {
                "faces" => "faces",
                "animals" => "animal",
                "focus_point" => "focus point",
                _ => "whole image",
            };
            if score.is_none() {
                s.reason = format!("no detail to judge sharpness on ({what})");
            } else if group.len() > 1 {
                let by = score.map_or(1.0, |x| 1.0 - detail(x) / detail(best).max(1e-6));
                s.softer_by = Some(by);
                if by <= 0.0 {
                    s.tag = "best_of_burst".into();
                    s.reason = format!("best of {} similar frames ({what})", group.len());
                } else if by >= t.softer {
                    s.tag = "softer".into();
                    s.reason = format!(
                        "softer than the best of {} similar frames by {:.0}% ({what})",
                        group.len(),
                        by * 100.0
                    );
                }
            } else if let Some(x) = score {
                let thr = if basis == "whole_image" {
                    t.blurry_whole
                } else {
                    t.blurry_subject
                };
                if x < thr {
                    s.tag = "blurry".into();
                    s.reason = format!("likely blurry ({what})");
                }
            }
            let counted = m.faces.len();
            let soft = m.faces.iter().filter(|f| f.soft).count();
            let closed = m.faces.iter().filter(|f| f.eyes_closed).count();
            if m.faces.iter().any(|f| f.main && f.eyes_closed) {
                s.tag = "eyes_closed".into();
            }
            let mut notes = Vec::new();
            if closed > 0 {
                notes.push(format!("eyes closed: {closed} of {counted} faces"));
            }
            if soft > 0 {
                notes.push(format!("{soft} of {counted} faces soft"));
            }
            if !notes.is_empty() {
                s.reason = [s.reason.clone(), notes.join(", ")]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join("; ");
            }
            if s.reason.is_empty() {
                s.reason = format!("looks sharp ({what})");
            }
            out.push(s);
        }
        i = j;
    }
    out
}

#[derive(Debug)]
pub enum Error {
    /// An id in `ids` is not in the index.
    NoPhoto(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoPhoto(id) => write!(f, "no photo {id}"),
            Error::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Other(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Other(e.to_string())
    }
}

/// One stored suggestion; `blake3` is the index row's hash (= the library hash).
#[derive(Debug, Serialize)]
pub struct PhotoSuggestion {
    pub id: String,
    pub blake3: String,
    /// The working copy the app hashes into the library before it sets a flag.
    pub path: String,
    pub suggestion: Suggestion,
}

/// What `suggest` did (the CLI prints most of it).
#[derive(Debug, Serialize)]
pub struct SuggestReport {
    pub measured: usize,
    pub failed: Vec<serde_json::Value>,
    pub tags: std::collections::BTreeMap<String, u64>,
    pub bursts: usize,
    pub animals_model: bool,
    pub tuning: Tuning,
    pub photos: Vec<PhotoSuggestion>,
    /// Cancel was requested: nothing was decided or stored (`photos` is empty, `tags` and
    /// `bursts` are empty/0); `measured` is how many photos were measured before it stopped.
    pub cancelled: bool,
    /// Photos left out because they are not RAW: the sharpness limits are tuned on RAW data.
    pub skipped: u64,
}

fn locked<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `suggest` can measure this photo (a JPEG, PNG or TIFF is skipped).
pub(crate) fn measurable(p: &crate::index::Photo) -> bool {
    !crate::render::is_raster(std::path::Path::new(&p.cache_path))
}

/// Measure RAW photos (all, or `ids`) on `jobs` threads, group bursts, store the suggestions.
/// Progress per photo; cancel stops taking new photos (a photo being measured finishes first).
/// Cancelled → `Ok` with `cancelled: true`, nothing decided or stored. Without the `clip`
/// feature every photo fails (same message as ever).
pub fn suggest(
    ix: &crate::index::Index,
    ids: &[String],
    jobs: usize,
    progress: &(dyn Fn(crate::library::Progress) + Sync),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<SuggestReport, Error> {
    use std::sync::atomic::{AtomicU64, Ordering};
    let photos = if ids.is_empty() {
        ix.all()?
    } else {
        ids.iter()
            .map(|id| -> Result<_, Error> { ix.get(id)?.ok_or_else(|| Error::NoPhoto(id.clone())) })
            .collect::<Result<Vec<_>, Error>>()?
    };
    let (photos, other): (Vec<_>, Vec<_>) = photos.into_iter().partition(measurable);
    let skipped = other.len() as u64;
    let hashes: std::collections::HashMap<&str, (&str, &str)> = photos
        .iter()
        .map(|p| (p.id.as_str(), (p.blake3.as_str(), p.cache_path.as_str())))
        .collect();
    let t = Tuning::default();
    let total = photos.len() as u64;
    let done = AtomicU64::new(0);
    let queue = std::sync::Mutex::new(photos.iter().enumerate());
    let results = std::sync::Mutex::new(vec![None; photos.len()]);
    let mut failed = Vec::new();
    #[cfg(feature = "clip")]
    let animals = crate::faces::yolox_present();
    #[cfg(not(feature = "clip"))]
    let animals = false;
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..jobs.max(1).min(photos.len()))
            .map(|_| {
                s.spawn(|| {
                    let mut errs = Vec::new();
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let Some((i, p)) = locked(&queue).next() else {
                            break;
                        };
                        #[cfg(feature = "clip")]
                        let r = measure(&p.id, p.cache_path.as_ref(), &t);
                        #[cfg(not(feature = "clip"))]
                        let r: Result<Measure, String> =
                            Err("built without the `clip` feature".into());
                        match r {
                            Ok(m) => {
                                if let Some(slot) = locked(&results).get_mut(i) {
                                    *slot = Some(m);
                                }
                            }
                            Err(e) => errs.push(serde_json::json!({ "id": p.id, "error": e })),
                        }
                        progress(crate::library::Progress {
                            done: done.fetch_add(1, Ordering::Relaxed) + 1,
                            total,
                            current: Some(p.cache_path.clone().into()),
                        });
                    }
                    errs
                })
            })
            .collect();
        for h in hs {
            match h.join() {
                Ok(errs) => failed.extend(errs),
                Err(_) => failed.push(serde_json::json!({
                    "id": null,
                    "error": "a worker stopped unexpectedly; the photo it was measuring is not counted",
                })),
            }
        }
    });
    let ms: Vec<Measure> = results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .flatten()
        .collect();
    let cancelled = cancel.load(Ordering::Relaxed);
    if cancelled {
        return Ok(SuggestReport {
            measured: ms.len(),
            failed,
            tags: Default::default(),
            bursts: 0,
            animals_model: animals,
            tuning: t,
            photos: Vec::new(),
            cancelled,
            skipped,
        });
    }
    let sugg = decide(&ms, &t);
    let mut tags = std::collections::BTreeMap::<String, u64>::new();
    let mut per = Vec::new();
    for (m, s) in ms.iter().zip(&sugg) {
        *tags.entry(s.tag.clone()).or_default() += 1;
        let (blake3, path) = hashes
            .get(m.id.as_str())
            .ok_or_else(|| Error::Other(format!("measured {} is not in the photo list", m.id)))?;
        ix.set_suggestion(&m.id, &serde_json::to_string(s)?)?;
        per.push(PhotoSuggestion {
            id: m.id.clone(),
            blake3: blake3.to_string(),
            path: path.to_string(),
            suggestion: s.clone(),
        });
    }
    Ok(SuggestReport {
        measured: ms.len(),
        failed,
        tags,
        bursts: sugg
            .iter()
            .map(|s| s.burst)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        animals_model: animals,
        tuning: t,
        photos: per,
        cancelled,
        skipped,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn time_and_rotation() {
        assert_eq!(parse_time("1970:01:01 00:00:00"), Some(0));
        let a = parse_time("2026:09:12 14:12:57").unwrap();
        assert_eq!(parse_time("2026:09:12 14:12:58").unwrap() - a, 1);
        assert_eq!(
            parse_time("2026:09:13 00:00:00").unwrap() - parse_time("2026:09:12 00:00:00").unwrap(),
            86400
        );
        assert_eq!(rotate_norm(0.25, 0.1, 6), (0.9, 0.25));
        assert_eq!(rotate_norm(0.25, 0.1, 8), (0.1, 0.75));
    }

    #[test]
    fn upright_rotates_like_image_crate() {
        // 3×2 image, values = index; compare with image::imageops::rotate90.
        let g = Grey {
            w: 3,
            h: 2,
            px: (0..6).map(|v| v as f32).collect(),
        };
        let img = image::ImageBuffer::<image::Luma<f32>, _>::from_raw(3, 2, g.px.clone()).unwrap();
        let r = image::imageops::rotate90(&img);
        let u = upright(g, 6);
        assert_eq!((u.w, u.h), (2, 3));
        assert_eq!(u.px, r.into_raw());
    }

    #[test]
    fn sharp_beats_blurred_and_flat_is_none() {
        let (w, h) = (128, 128);
        let sharp: Vec<f32> = (0..w * h)
            .map(|i| {
                if (i % w) < w / 2 + (i / w) / 8 {
                    0.8
                } else {
                    0.2
                }
            })
            .collect();
        let g = Grey { w, h, px: sharp };
        // Box-blur it (radius 2) for the soft version.
        let mut soft = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let (mut s, mut k) = (0.0, 0.0);
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                        if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                            s += g.at(xx as usize, yy as usize);
                            k += 1.0;
                        }
                    }
                }
                soft[y * w + x] = s / k;
            }
        }
        let s1 = sharpness(&g, 0.1, 0.1, 0.9, 0.9).unwrap();
        let s2 = sharpness(&Grey { w, h, px: soft }, 0.1, 0.1, 0.9, 0.9).unwrap();
        assert!(s1 > 2.0 && s2 < 1.6, "{s1} vs {s2}");
        let flat = Grey {
            w,
            h,
            px: vec![0.5; w * h],
        };
        assert!(sharpness(&flat, 0.0, 0.0, 1.0, 1.0).is_none());
    }

    #[test]
    fn decide_marks_best_softer_and_blurry() {
        let t = Tuning::default();
        let m = |id: &str, time: i64, whole: f32| Measure {
            id: id.into(),
            time: Some(time),
            thumb: Some((0..256).map(|i| i as f32).collect()),
            whole: Some(whole),
            ..Default::default()
        };
        let s = decide(
            &[
                m("a", 0, 3.0),
                m("b", 1, 2.0),
                m("c", 1, 2.9),
                m("d", 60, 0.3),
            ],
            &t,
        );
        let tags: Vec<_> = s.iter().map(|x| x.tag.as_str()).collect();
        assert_eq!(tags, ["best_of_burst", "softer", "ok", "blurry"]);
        assert_eq!(s[1].burst_size, 3);
        assert!(s[1].reason.contains("50%"), "{}", s[1].reason);
    }

    #[test]
    fn soft_faces_on_the_detail_scale() {
        let face = |s: f32| FaceNote {
            bbox: [0.0; 4],
            main: true,
            sharpness: Some(s),
            ear: None,
            eyes_closed: false,
            soft: false,
        };
        let mut f = vec![face(2.0), face(1.8), face(1.3)];
        mark_soft_faces(&mut f, &Tuning::default());
        assert_eq!(
            f.iter().map(|x| x.soft).collect::<Vec<_>>(),
            [false, false, true]
        );
    }

    #[test]
    fn bursts_need_time_and_look() {
        let a: Vec<f32> = (0..256).map(|i| i as f32).collect();
        let b: Vec<f32> = a.iter().rev().copied().collect();
        let f = [
            (Some(10), Some(&a[..])),
            (Some(11), Some(&a[..])),
            (Some(11), Some(&b[..])), // looks different → new burst
            (Some(30), Some(&b[..])), // too late → new burst
            (Some(30), None),
        ];
        assert_eq!(bursts(&f, 1, 0.7), vec![0, 0, 1, 2, 3]);
        assert!((thumb_corr(&a, &a) - 1.0).abs() < 1e-5 && thumb_corr(&a, &b) < -0.9);
    }

    #[test]
    fn focus_location_from_minimal_tiff() {
        // II*\0, IFD0@8: 1 entry ExifIFD→26; Exif@26: 1 entry MakerNote→44; MN@44: 1 entry 0x2027 → data@62.
        let mut b = vec![0u8; 80];
        b[0..4].copy_from_slice(b"II*\0");
        b[4..8].copy_from_slice(&8u32.to_le_bytes());
        let entry = |b: &mut Vec<u8>, at: usize, tag: u16, ty: u16, n: u32, v: u32| {
            b[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
            let e = at + 2;
            b[e..e + 2].copy_from_slice(&tag.to_le_bytes());
            b[e + 2..e + 4].copy_from_slice(&ty.to_le_bytes());
            b[e + 4..e + 8].copy_from_slice(&n.to_le_bytes());
            b[e + 8..e + 12].copy_from_slice(&v.to_le_bytes());
        };
        entry(&mut b, 8, 0x8769, 4, 1, 26);
        entry(&mut b, 26, 0x927C, 7, 10, 44);
        entry(&mut b, 44, 0x2027, 3, 4, 62);
        for (i, v) in [6000u16, 4000, 3946, 2658].iter().enumerate() {
            b[62 + 2 * i..64 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(focus_location(&b), Some([6000, 4000, 3946, 2658]));
        assert_eq!(focus_location(b"nope"), None);
    }

    #[test]
    fn focus_map_ranks_sharp_half_above_blurred_half() {
        let (w, h) = (512usize, 384usize);
        // Base crisp checkerboard/stripe pattern across the whole frame.
        let mut sharp = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let s = if ((x / 8) + (y / 8)) % 2 == 0 {
                    0.85
                } else {
                    0.15
                };
                sharp[y * w + x] = s;
            }
        }
        // Strongly blur a copy (several 5×5 box-blur passes) for the right half.
        let mut blurred = sharp.clone();
        let mut tmp = vec![0.0f32; w * h];
        for _ in 0..6 {
            for y in 0..h {
                for x in 0..w {
                    let mut sum = 0.0f32;
                    let mut n = 0.0f32;
                    for dy in -2i32..=2 {
                        let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                        for dx in -2i32..=2 {
                            let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                            sum += blurred[yy * w + xx];
                            n += 1.0;
                        }
                    }
                    tmp[y * w + x] = sum / n;
                }
            }
            std::mem::swap(&mut blurred, &mut tmp);
        }
        let mut px = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                px[y * w + x] = if x < w / 2 {
                    sharp[y * w + x]
                } else {
                    blurred[y * w + x]
                };
            }
        }
        let map = focus_map(&Grey { w, h, px }, FOCUS_MAP_COLS, FOCUS_MAP_ROWS);
        assert_eq!(map.cols, FOCUS_MAP_COLS as u32);
        assert_eq!(map.rows, FOCUS_MAP_ROWS as u32);
        assert_eq!(map.scores.len(), FOCUS_MAP_COLS * FOCUS_MAP_ROWS);

        let mut left_scores = Vec::new();
        let mut right_scores = Vec::new();
        for r in 0..FOCUS_MAP_ROWS {
            for c in 0..FOCUS_MAP_COLS {
                let score = map.scores[r * FOCUS_MAP_COLS + c];
                if c < FOCUS_MAP_COLS / 2 - 1 {
                    left_scores.push(score);
                } else if c > FOCUS_MAP_COLS / 2 {
                    right_scores.push(score);
                }
            }
        }
        let left_min = left_scores.iter().copied().fold(f32::MAX, f32::min);
        let right_max = right_scores.iter().copied().fold(0.0f32, f32::max);
        assert!(
            left_min > right_max + 0.3,
            "every sharp-half tile ({left_min}) must outscore every blurred-half tile ({right_max})"
        );
    }
}

/// `RAWFLOW_SAMPLE=/path/DSC01406.ARW cargo test -p rawflow-core --release real_arw -- --ignored --nocapture`
#[test]
#[ignore]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
fn real_arw() {
    let p = std::env::var("RAWFLOW_SAMPLE").unwrap();
    let t = std::time::Instant::now();
    let f = read_raw(Path::new(&p)).unwrap();
    println!(
        "{}x{} time {:?} focus {:?} raw {:?} global {:?} in {:?}",
        f.grey.w,
        f.grey.h,
        f.time,
        f.focus,
        focus_location(&std::fs::read(&p).unwrap()),
        global_sharpness(&f.grey),
        t.elapsed()
    );
}

/// Writes the focus-point crop of each ARW as `<out>/<score>_<name>.png` (tuning aid).
/// `RAWFLOW_SAMPLES="a.ARW b.ARW" RAWFLOW_OUT=dir cargo test -p rawflow-core --release dump_focus_crops -- --ignored`
#[test]
#[ignore]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
fn dump_focus_crops() {
    let out = std::env::var("RAWFLOW_OUT").unwrap();
    for p in std::env::var("RAWFLOW_SAMPLES").unwrap().split_whitespace() {
        let f = read_raw(Path::new(p)).unwrap();
        let Some((fx, fy)) = f.focus else { continue };
        let (r, g) = (0.04, &f.grey);
        let s = sharpness(g, fx - r, fy - r * 1.5, fx + r, fy + r * 1.5).unwrap_or(-1.0);
        let (x0, y0) = (
            ((fx - r).max(0.0) * g.w as f32) as u32,
            ((fy - r * 1.5).max(0.0) * g.h as f32) as u32,
        );
        let (cw, ch) = ((2.0 * r * g.w as f32) as u32, (3.0 * r * g.h as f32) as u32);
        let img = image::GrayImage::from_fn(cw, ch, |x, y| {
            let (xx, yy) = ((x0 + x).min(g.w as u32 - 1), (y0 + y).min(g.h as u32 - 1));
            image::Luma([(g.at(xx as usize, yy as usize).min(1.0) * 255.0) as u8])
        });
        let name = Path::new(p)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        img.save(format!("{out}/{s:.3}_{name}.png")).unwrap();
    }
}
