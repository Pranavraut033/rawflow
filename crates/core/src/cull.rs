// SPDX-License-Identifier: GPL-3.0-or-later
//! Cull suggestions (SPEC §3e): sharpness where it matters, judged within the burst.
//! Suggestions only; the human flag (`cull set`) is never changed here.

use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawsource::RawSource;
use serde::Serialize;
use std::path::Path;

/// Half-size grey image, upright, perceptual (sqrt of linear). Made from the Bayer mosaic by
/// summing each 2×2 block, so no demosaic is needed (≈ LibRaw `half_size`).
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Grey {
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

pub fn read_raw(arw: &Path) -> Result<RawFacts, String> {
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
    for y in 0..h {
        for x in 0..w {
            let i = 2 * y * mw + 2 * x;
            let s = m.data[i] + m.data[i + 1] + m.data[i + mw] + m.data[i + mw + 1];
            px[y * w + x] = (s * 0.25).max(0.0).sqrt();
        }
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
    let le = match b.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| {
        let x: [u8; 2] = b.get(o..o + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(x)
        } else {
            u16::from_be_bytes(x)
        })
    };
    let u32_at = |o: usize| {
        let x: [u8; 4] = b.get(o..o + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(x)
        } else {
            u32::from_be_bytes(x)
        })
    };
    // Returns (type, count, value-or-offset field position) for `tag` in the IFD at `ifd`.
    let find = |ifd: usize, tag: u16| -> Option<(u16, u32, usize)> {
        let n = u16_at(ifd)? as usize;
        (0..n.min(1000)).find_map(|i| {
            let e = ifd + 2 + i * 12;
            (u16_at(e)? == tag).then(|| Some((u16_at(e + 2)?, u32_at(e + 4)?, e + 8)))?
        })
    };
    let ifd0 = u32_at(4)? as usize;
    let exif = u32_at(find(ifd0, 0x8769)?.2)? as usize;
    let (_, _, mn_field) = find(exif, 0x927C)?;
    let mut mn = u32_at(mn_field)? as usize;
    if b.get(mn..mn + 4)? == b"SONY" {
        mn += 12; // "SONY DSC \0\0\0" header on some models
    }
    let (ty, count, f) = find(mn, 0x2027)?;
    if ty != 3 || count != 4 {
        return None;
    }
    let off = u32_at(f)? as usize; // 8 bytes > 4: stored at an offset
    Some([
        u16_at(off)? as u32,
        u16_at(off + 2)? as u32,
        u16_at(off + 4)? as u32,
        u16_at(off + 6)? as u32,
    ])
}

// ---------- sharpness ----------

/// High-frequency energy normalised by local contrast, on a region of the grey image
/// (normalised coords). Higher = sharper. None if the region is too small or flat.
pub fn sharpness(g: &Grey, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<f32> {
    let cx = |v: f32| ((v.clamp(0.0, 1.0)) * (g.w - 1) as f32) as usize;
    let cy = |v: f32| ((v.clamp(0.0, 1.0)) * (g.h - 1) as f32) as usize;
    let (ax, bx, ay, by) = (
        cx(x0).max(1),
        cx(x1).min(g.w - 2),
        cy(y0).max(1),
        cy(y1).min(g.h - 2),
    );
    if bx < ax + 8 || by < ay + 8 {
        return None;
    }
    let (mut hf, mut s, mut s2, mut n) = (0f64, 0f64, 0f64, 0f64);
    for y in ay..=by {
        for x in ax..=bx {
            let c = g.at(x, y);
            let lap = 4.0 * c - g.at(x - 1, y) - g.at(x + 1, y) - g.at(x, y - 1) - g.at(x, y + 1);
            hf += (lap * lap) as f64;
            s += c as f64;
            s2 += (c * c) as f64;
            n += 1.0;
        }
    }
    let var = s2 / n - (s / n).powi(2);
    // ponytail: flat regions (sky) carry only noise; their ratio means nothing.
    if var < 1e-4 {
        return None;
    }
    Some(((hf / n) / var).sqrt() as f32)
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
    Some(v[(v.len() * 9 / 10).min(v.len() - 1)])
}

// ---------- bursts ----------

/// 16×16 grey thumbnail of the (upright) preview, for "do these frames look the same?".
pub fn thumb(img: &image::DynamicImage) -> Vec<f32> {
    img.resize_exact(16, 16, image::imageops::FilterType::Triangle)
        .to_luma8()
        .into_raw()
        .into_iter()
        .map(|p| p as f32 / 255.0)
        .collect()
}

pub fn thumb_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32
}

/// Group consecutive frames (in id order) into bursts: close in time and similar-looking.
/// Returns a burst index per frame.
pub fn bursts(
    frames: &[(Option<i64>, Option<&[f32]>)],
    max_gap_s: i64,
    max_diff: f32,
) -> Vec<usize> {
    let mut out = Vec::with_capacity(frames.len());
    let mut b = 0;
    for i in 0..frames.len() {
        if i > 0 {
            let (t0, a) = frames[i - 1];
            let (t1, c) = frames[i];
            let same = matches!((t0, t1), (Some(x), Some(y)) if (y - x).abs() <= max_gap_s)
                && matches!((a, c), (Some(a), Some(c)) if thumb_diff(a, c) <= max_diff);
            if !same {
                b += 1;
            }
        }
        out.push(b);
    }
    out
}

/// What `cull suggest` stores per photo (as JSON in the index).
#[derive(Debug, Clone, Serialize, Default)]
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

#[derive(Debug, Clone, Serialize)]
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

#[cfg(test)]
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
                if ((i % w) / 4 + (i / w) / 4) % 2 == 0 {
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
        assert!(s1 > 1.5 * s2, "{s1} vs {s2}");
        let flat = Grey {
            w,
            h,
            px: vec![0.5; w * h],
        };
        assert!(sharpness(&flat, 0.0, 0.0, 1.0, 1.0).is_none());
    }

    #[test]
    fn bursts_need_time_and_look() {
        let a = vec![0.2f32; 256];
        let b = vec![0.8f32; 256];
        let f = [
            (Some(10), Some(&a[..])),
            (Some(11), Some(&a[..])),
            (Some(11), Some(&b[..])), // looks different → new burst
            (Some(30), Some(&b[..])), // too late → new burst
            (Some(30), None),
        ];
        assert_eq!(bursts(&f, 1, 0.05), vec![0, 0, 1, 2, 3]);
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
}

/// `RAWFLOW_SAMPLE=/path/DSC01406.ARW cargo test -p rawflow-core --release real_arw -- --ignored --nocapture`
#[test]
#[ignore]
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
