// SPDX-License-Identifier: GPL-3.0-or-later
//! `.cube` 3D LUTs: strict parser, tetrahedral interpolation, HaldCLUT conversion.
//! Display-referred (sRGB-encoded) input only in v1 (research/editing-presets.md §4).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;

pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_SIZE: usize = 65;

#[derive(Debug, Clone)]
pub struct Lut {
    pub size: usize,
    pub title: Option<String>,
    min: [f32; 3],
    max: [f32; 3],
    /// RGB triples, red changing fastest (the .cube order).
    data: Vec<[f32; 3]>,
}

impl Lut {
    pub fn load(path: &Path) -> Result<Self, String> {
        let len = std::fs::metadata(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .len();
        if len > MAX_BYTES {
            return Err(format!(
                "{}: {len} bytes, limit {MAX_BYTES}",
                path.display()
            ));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let (mut size, mut title, mut min, mut max) = (0usize, None, [0f32; 3], [1f32; 3]);
        let mut data = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split_whitespace();
            let Some(head) = it.next() else {
                continue;
            };
            let nums = |it: std::str::SplitWhitespace| -> Result<[f32; 3], String> {
                let v: Vec<f32> = it
                    .map(|x| x.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("line {}: bad number", n + 1))?;
                let a: [f32; 3] = v
                    .try_into()
                    .map_err(|_| format!("line {}: need 3 values", n + 1))?;
                if a.iter().all(|x| x.is_finite()) {
                    Ok(a)
                } else {
                    Err(format!("line {}: non-finite value", n + 1))
                }
            };
            match head {
                "TITLE" => {
                    title = Some(
                        line.get(5..)
                            .unwrap_or_default()
                            .trim()
                            .trim_matches('"')
                            .to_string(),
                    )
                }
                "LUT_3D_SIZE" => {
                    size = it
                        .next()
                        .and_then(|s| s.parse().ok())
                        .ok_or("bad LUT_3D_SIZE")?;
                    if !(2..=MAX_SIZE).contains(&size) {
                        return Err(format!("LUT_3D_SIZE {size} outside 2..={MAX_SIZE}"));
                    }
                }
                "LUT_1D_SIZE" => return Err("1D LUTs are not supported".into()),
                "DOMAIN_MIN" => min = nums(it)?,
                "DOMAIN_MAX" => max = nums(it)?,
                "LUT_3D_INPUT_RANGE" => {
                    let v: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
                    let [lo, hi] = v[..] else {
                        return Err(format!("line {}: LUT_3D_INPUT_RANGE needs 2 values", n + 1));
                    };
                    min = [lo; 3];
                    max = [hi; 3];
                }
                _ if head.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') => {
                    data.push(nums(line.split_whitespace())?)
                }
                _ => return Err(format!("line {}: unknown keyword {head}", n + 1)),
            }
        }
        if size == 0 {
            return Err("missing LUT_3D_SIZE".into());
        }
        if data.len() != size * size * size {
            return Err(format!(
                "expected {} entries, found {}",
                size * size * size,
                data.len()
            ));
        }
        if min.iter().zip(&max).any(|(lo, hi)| hi <= lo) {
            return Err("DOMAIN_MAX must exceed DOMAIN_MIN".into());
        }
        Ok(Self {
            size,
            title,
            min,
            max,
            data,
        })
    }

    pub fn identity(size: usize) -> Self {
        let s = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push([r as f32 / s, g as f32 / s, b as f32 / s]);
                }
            }
        }
        Self {
            size,
            title: None,
            min: [0.0; 3],
            max: [1.0; 3],
            data,
        }
    }

    // proven: data holds size³ entries (parse, identity, from_hald and resample all build it so),
    // and apply keeps r, g, b below size (i0 ≤ size - 2, so the +1 neighbours stay in range).
    #[allow(clippy::indexing_slicing)]
    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[(b * self.size + g) * self.size + r]
    }

    /// Tetrahedral interpolation (as in darktable's lut3d default).
    // proven: the per-channel arrays have 3 entries (k in 0..3); i0 ≤ size - 2 and f in 0..=1
    // (the input is clamped), so every `at` call and weight index is in range. Hot per-pixel path:
    // no allocation, no change to the arithmetic.
    #[allow(clippy::indexing_slicing)]
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let n = (self.size - 1) as f32;
        let mut i0 = [0usize; 3];
        let mut f = [0f32; 3];
        for k in 0..3 {
            let x = ((c[k] - self.min[k]) / (self.max[k] - self.min[k])).clamp(0.0, 1.0) * n;
            let i = (x.floor() as usize).min(self.size - 2);
            i0[k] = i;
            f[k] = x - i as f32;
        }
        let [r, g, b] = i0;
        let [fr, fg, fb] = f;
        let c000 = self.at(r, g, b);
        let c111 = self.at(r + 1, g + 1, b + 1);
        let mix = |w: [f32; 4], p: [[f32; 3]; 4]| -> [f32; 3] {
            std::array::from_fn(|k| {
                w[0] * p[0][k] + w[1] * p[1][k] + w[2] * p[2][k] + w[3] * p[3][k]
            })
        };
        if fr > fg {
            if fg > fb {
                mix(
                    [1.0 - fr, fr - fg, fg - fb, fb],
                    [c000, self.at(r + 1, g, b), self.at(r + 1, g + 1, b), c111],
                )
            } else if fr > fb {
                mix(
                    [1.0 - fr, fr - fb, fb - fg, fg],
                    [c000, self.at(r + 1, g, b), self.at(r + 1, g, b + 1), c111],
                )
            } else {
                mix(
                    [1.0 - fb, fb - fr, fr - fg, fg],
                    [c000, self.at(r, g, b + 1), self.at(r + 1, g, b + 1), c111],
                )
            }
        } else if fb > fg {
            mix(
                [1.0 - fb, fb - fg, fg - fr, fr],
                [c000, self.at(r, g, b + 1), self.at(r, g + 1, b + 1), c111],
            )
        } else if fb > fr {
            mix(
                [1.0 - fg, fg - fb, fb - fr, fr],
                [c000, self.at(r, g + 1, b), self.at(r, g + 1, b + 1), c111],
            )
        } else {
            mix(
                [1.0 - fg, fg - fr, fr - fb, fb],
                [c000, self.at(r, g + 1, b), self.at(r + 1, g + 1, b), c111],
            )
        }
    }

    /// HaldCLUT image (level L: L³×L³ pixels, L² entries per axis) → LUT.
    pub fn from_hald(img: &image::RgbImage) -> Result<Self, String> {
        let (w, h) = img.dimensions();
        let level = (1..=16u32)
            .find(|l| l * l * l == w)
            .ok_or(format!("{w}×{h} is not a HaldCLUT"))?;
        if w != h {
            return Err("HaldCLUT must be square".into());
        }
        if level < 2 {
            return Err("HaldCLUT must be at least level 2 (a 1×1 image has no grid)".into());
        }
        let size = (level * level) as usize; // may exceed MAX_SIZE; callers resample()
                                             // Hald order: red fastest, then green, then blue — same as .cube.
        let data = img
            .pixels()
            .map(|p| {
                [
                    p[0] as f32 / 255.0,
                    p[1] as f32 / 255.0,
                    p[2] as f32 / 255.0,
                ]
            })
            .collect();
        Ok(Self {
            size,
            title: None,
            min: [0.0; 3],
            max: [1.0; 3],
            data,
        })
    }

    /// Re-grid to `n`³ by sampling this LUT (keeps bundled files small: 33³ ≈ 1 MB).
    // proven: the per-channel arrays have 3 entries (k in 0..3, the index array is [r, g, b]).
    #[allow(clippy::indexing_slicing)]
    pub fn resample(&self, n: usize) -> Self {
        let s = (n - 1) as f32;
        let mut data = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let c: [f32; 3] = std::array::from_fn(|k| {
                        self.min[k] + [r, g, b][k] as f32 / s * (self.max[k] - self.min[k])
                    });
                    data.push(self.apply(c));
                }
            }
        }
        Self {
            size: n,
            title: self.title.clone(),
            min: self.min,
            max: self.max,
            data,
        }
    }

    pub fn with_title(mut self, t: &str) -> Self {
        self.title = Some(t.to_string());
        self
    }

    pub fn to_cube(&self) -> String {
        let mut s = String::new();
        if let Some(t) = &self.title {
            s += &format!("TITLE \"{t}\"\n");
        }
        s += &format!("LUT_3D_SIZE {}\n", self.size);
        for c in &self.data {
            s += &format!("{:.6} {:.6} {:.6}\n", c[0], c[1], c[2]);
        }
        s
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_identity_and_roundtrips() {
        let l = Lut::parse(&Lut::identity(17).to_cube()).unwrap();
        for c in [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.3, 0.7, 0.1],
            [0.91, 0.05, 0.55],
            [0.5, 0.5, 0.9],
        ] {
            let o = l.apply(c);
            assert!((0..3).all(|k| (o[k] - c[k]).abs() < 1e-5), "{c:?} -> {o:?}");
        }
    }

    #[test]
    fn swaps_channels_exactly_on_a_linear_lut() {
        // r'=b, g'=g, b'=r is linear, so tetrahedral must reproduce it exactly.
        let mut l = Lut::identity(5);
        l.data.iter_mut().for_each(|c| *c = [c[2], c[1], c[0]]);
        let o = l.apply([0.2, 0.4, 0.9]);
        assert!((o[0] - 0.9).abs() < 1e-5 && (o[2] - 0.2).abs() < 1e-5);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(Lut::parse("LUT_1D_SIZE 4\n").is_err());
        assert!(Lut::parse("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(Lut::parse("LUT_3D_SIZE 200\n").is_err());
        assert!(Lut::parse(
            "LUT_3D_SIZE 2\n0 0 nan\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n"
        )
        .is_err());
        assert!(Lut::parse("FOO 1\n").is_err());
    }

    #[test]
    fn hald_level_2_converts() {
        let img = image::RgbImage::from_fn(8, 8, |x, y| {
            let i = (y * 8 + x) as usize; // entry index, red fastest over 4 levels
            let (r, g, b) = (i % 4, (i / 4) % 4, i / 16);
            image::Rgb([(r * 85) as u8, (g * 85) as u8, (b * 85) as u8])
        });
        let l = Lut::from_hald(&img).unwrap();
        assert_eq!(l.size, 4);
        let o = l.apply([0.4, 0.2, 0.8]);
        assert!((0..3).all(|k| (o[k] - [0.4, 0.2, 0.8][k]).abs() < 1e-3));
        let r = l.resample(9);
        assert_eq!(r.size, 9);
        let ro = r.apply([0.4, 0.2, 0.8]);
        assert!((0..3).all(|k| (ro[k] - [0.4, 0.2, 0.8][k]).abs() < 1e-3));
    }
}
