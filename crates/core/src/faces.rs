// SPDX-License-Identifier: GPL-3.0-or-later
//! Subject detectors for cull suggestions (SPEC §3e) and, YuNet alone, for automatic exposure (S02 §3.3d), all on ONNX Runtime:
//! - YuNet faces + 5 points (MIT, bundled), on the upright embedded preview;
//! - MediaPipe Face Mesh V2 (Apache-2.0, bundled, converted to ONNX) for eye landmarks → blinks;
//! - YOLOX-S (Apache-2.0, opt-in download) for COCO animals.
//!
//! Licences and sources: crates/core/models/NOTICE.md.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(not(feature = "clip"), allow(dead_code))] // detectors need ONNX Runtime

use std::path::PathBuf;

pub const YOLOX_ID: &str = "yolox-s-2022nov-int8";
pub const YOLOX_FILE: &str = "object_detection_yolox_2022nov_int8.onnx";
pub const YOLOX_URL: &str = "https://media.githubusercontent.com/media/opencv/opencv_zoo/48b10fa505aeb51fbd127fc60a5c660040e823b7/models/object_detection_yolox/object_detection_yolox_2022nov_int8.onnx";
pub const YOLOX_BYTES: u64 = 9_079_452;
pub const YOLOX_BLAKE3: &str = "54e6aa6cddef13ed4c868dfa317607d1437c5d10beb16cefdb5b1d143002f192";
pub const YOLOX_LICENSE: &str = "Apache-2.0 (YOLOX by Megvii; file from opencv_zoo)";

/// COCO class ids (0-based, YOLOX order) that count as animals.
const ANIMALS: [(usize, &str); 10] = [
    (14, "bird"),
    (15, "cat"),
    (16, "dog"),
    (17, "horse"),
    (18, "sheep"),
    (19, "cow"),
    (20, "elephant"),
    (21, "bear"),
    (22, "zebra"),
    (23, "giraffe"),
];

pub fn yolox_path() -> PathBuf {
    crate::shoot::data_dir()
        .join("models")
        .join(YOLOX_ID)
        .join(YOLOX_FILE)
}

pub fn yolox_present() -> bool {
    std::fs::metadata(yolox_path()).is_ok_and(|m| m.len() == YOLOX_BYTES)
}

/// A face in the upright preview, normalised 0..1.
#[derive(Debug, Clone)]
pub struct Face {
    pub bbox: [f32; 4],
    pub score: f32,
    /// Eye centres from YuNet (normalised).
    pub eyes: [(f32, f32); 2],
}

#[derive(Debug, Clone)]
pub struct Animal {
    pub bbox: [f32; 4],
    pub class: &'static str,
    pub score: f32,
}

/// Eye aspect ratio from Face Mesh landmarks (478×3, crop pixel units), mean of both eyes.
/// ≈0.25–0.35 open, below ≈0.15 closed (Soukupová & Čech 2016 use 6 points per eye).
// proven: callers pass at least 478 * 3 values (ear() checks it); the largest index used is 387.
#[allow(clippy::indexing_slicing)]
pub fn eye_aspect_ratio(lm: &[f32]) -> f32 {
    let p = |i: usize| (lm[3 * i], lm[3 * i + 1]);
    let d = |a: usize, b: usize| {
        let ((x0, y0), (x1, y1)) = (p(a), p(b));
        ((x0 - x1).powi(2) + (y0 - y1).powi(2)).sqrt()
    };
    let ear = |[p1, p2, p3, p4, p5, p6]: [usize; 6]| {
        (d(p2, p6) + d(p3, p5)) / (2.0 * d(p1, p4)).max(1e-6)
    };
    (ear([33, 160, 158, 133, 153, 144]) + ear([362, 385, 387, 263, 373, 380])) / 2.0
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let iw = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let ih = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let i = iw * ih;
    let area = |r: &[f32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    i / (area(a) + area(b) - i).max(1e-9)
}

/// Greedy non-maximum suppression over (box, score, payload).
fn nms<T>(mut v: Vec<([f32; 4], f32, T)>, thr: f32) -> Vec<([f32; 4], f32, T)> {
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut keep: Vec<([f32; 4], f32, T)> = Vec::new();
    for d in v {
        if keep.iter().all(|k| iou(&k.0, &d.0) < thr) {
            keep.push(d);
        }
    }
    keep
}

/// Letterbox into a 640² BGR planar float tensor (0..255), image at the top-left.
/// Returns the tensor and the scale used.
// proven: rw and rh are clamped to S, so every pixel index y * S + x is below S * S and the
// three planes fit in the 3 * S * S tensor.
#[allow(clippy::indexing_slicing)]
fn letterbox_bgr(img: &image::RgbImage, pad: f32) -> (Vec<f32>, f32) {
    const S: usize = 640;
    let k = S as f32 / img.width().max(img.height()) as f32;
    let (rw, rh) = (
        ((img.width() as f32 * k).round() as u32).clamp(1, S as u32),
        ((img.height() as f32 * k).round() as u32).clamp(1, S as u32),
    );
    let r = image::imageops::resize(img, rw, rh, image::imageops::FilterType::Triangle);
    let mut t = vec![pad; 3 * S * S];
    for (x, y, p) in r.enumerate_pixels() {
        let i = y as usize * S + x as usize;
        t[i] = p[2] as f32;
        t[S * S + i] = p[1] as f32;
        t[2 * S * S + i] = p[0] as f32;
    }
    (t, k)
}

/// Clockwise turn that puts a decode of EXIF `orientation` upright. The four mirrored values stay mirrored: a mirrored
/// face is a face.
fn upright_turn(orientation: u16) -> u32 {
    match orientation {
        3 | 4 => 180,
        5 | 6 => 90,
        7 | 8 => 270,
        _ => 0,
    }
}

/// The decode `px` averaged down to about 640 pixels, turned upright, at `ev`.
fn upright_small(px: &[[f32; 3]], (w, h): (usize, usize), turn: u32, ev: f32) -> image::RgbImage {
    use crate::render::{srgb_encode, to_u8};
    let k = w.max(h).div_ceil(640).max(1);
    let gain = ev.exp2() / (k * k) as f32;
    let img = image::RgbImage::from_fn((w / k) as u32, (h / k) as u32, |x, y| {
        let (x, y) = (x as usize * k, y as usize * k);
        let mut sum = [0f32; 3];
        for y in y..y + k {
            for c in px.get(y * w + x..y * w + x + k).unwrap_or(&[]) {
                for (a, v) in sum.iter_mut().zip(c) {
                    *a += v.max(0.0);
                }
            }
        }
        image::Rgb(sum.map(|v| to_u8(srgb_encode((v * gain).min(1.0)))))
    });
    match turn {
        90 => image::imageops::rotate90(&img),
        180 => image::imageops::rotate180(&img),
        270 => image::imageops::rotate270(&img),
        _ => img,
    }
}

/// A box on the upright picture as a box on the decode, both in fractions.
fn to_decode([x0, y0, x1, y1]: [f32; 4], turn: u32) -> [f32; 4] {
    let ((ax, ay), (bx, by)) = (
        crate::geometry::unturn_fraction(turn, x0, y0),
        crate::geometry::unturn_fraction(turn, x1, y1),
    );
    [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)]
}

/// Faces the automatic exposure looks at (S02 §3.3d), measured on the sample photos (docs/spikes.md): a lower score, or a
/// side under this part of the picture's long side, is not sure enough or too small to matter.
const MAIN_SCORE: f32 = 0.8;
const MAIN_SIDE: f32 = 0.03;
/// Beside the largest face, only those with a side of at least this part of its side: not a passer-by.
const MAIN_OF_LARGEST: f32 = 0.7;
/// From this side on a face holds the exposure back in full; down to [`MAIN_SIDE`] ever less.
const FULL_SIDE: f32 = 0.06;

/// The side of a face box (√ of its area) as a part of the long side of a picture of size `(w, h)`.
fn side([x0, y0, x1, y1]: [f32; 4], (w, h): (f32, f32)) -> f32 {
    ((x1 - x0) * w * (y1 - y0) * h).sqrt() / w.max(h)
}

/// How much a main face counts for the automatic exposure, 0 to 1, so that a small lit one does not darken a whole photo.
pub(crate) fn main_weight(bbox: [f32; 4], (w, h): (usize, usize)) -> f32 {
    let over = side(bbox, (w as f32, h as f32)) - MAIN_SIDE;
    (over / (FULL_SIDE - MAIN_SIDE)).clamp(0.0, 1.0)
}

/// The boxes of the main faces among `found`, on a picture of size `(w, h)`.
pub(crate) fn main_boxes(found: &[Face], size: (f32, f32)) -> Vec<[f32; 4]> {
    let side = |f: &Face| side(f.bbox, size);
    let sure = || found.iter().filter(|f| f.score >= MAIN_SCORE);
    let least = (sure().map(side).fold(0.0, f32::max) * MAIN_OF_LARGEST).max(MAIN_SIDE);
    sure()
        .filter(|f| side(f) >= least)
        .map(|f| f.bbox)
        .collect()
}

/// The main faces of the RAW decode `px` as shot at `seen_ev`, as fractions of the decode. Empty when there is none or the
/// detector fails, and without the `clip` feature.
#[cfg(feature = "clip")]
pub(crate) fn in_decode(
    px: &[[f32; 3]],
    size: (usize, usize),
    orientation: u16,
    seen_ev: f32,
) -> Vec<[f32; 4]> {
    let turn = upright_turn(orientation);
    let img = upright_small(px, size, turn, seen_ev);
    let found = crate::mem::EXPOSURE_FACES
        .get(Detectors::load)
        .and_then(|mut d| d.faces(&img));
    match found {
        Ok(f) => main_boxes(&f, (img.width() as f32, img.height() as f32))
            .into_iter()
            .map(|b| to_decode(b, turn))
            .collect(),
        Err(e) => {
            eprintln!("auto exposure: the face detector failed, faces are not looked at: {e}");
            Vec::new()
        }
    }
}

#[cfg(not(feature = "clip"))]
pub(crate) fn in_decode(_: &[[f32; 3]], _: (usize, usize), _: u16, _: f32) -> Vec<[f32; 4]> {
    Vec::new()
}

#[cfg(feature = "clip")]
pub use detect::Detectors;

#[cfg(feature = "clip")]
mod detect {
    use super::*;
    use ort::session::Session;

    static YUNET: &[u8] = include_bytes!("../models/face_detection_yunet_2023mar.onnx");
    static MESH: &[u8] = include_bytes!("../models/face_mesh_v2.onnx");

    pub struct Detectors {
        yunet: Session,
        mesh: Session,
        yolox: Option<Session>,
    }

    /// On the CPU: CoreML (ort's macOS default) can't run the int8 animal model, and compiles the two face models for
    /// 4.6 s in every process (docs/spikes.md, Faces and automatic exposure).
    fn builder() -> Result<ort::session::builder::SessionBuilder, String> {
        Session::builder(crate::scene::ort_env()?)
            .map_err(|e| e.to_string())?
            .with_auto_device(ort::session::builder::AutoDevicePolicy::PreferCPU)
            .map_err(|e| e.to_string())
    }

    fn mem(b: &[u8]) -> Result<Session, String> {
        builder()?.commit_from_memory(b).map_err(|e| e.to_string())
    }

    fn yolox() -> Result<Session, String> {
        builder()?
            .commit_from_file(yolox_path())
            .map_err(|e| e.to_string())
    }

    impl Detectors {
        /// Faces and eyes, which are bundled; `follow_animals` adds the downloaded animal model.
        pub fn load() -> Result<Self, String> {
            Ok(Self {
                yunet: mem(YUNET)?,
                mesh: mem(MESH)?,
                yolox: None,
            })
        }

        /// Whether animals can be found: while the YOLOX file is there. It is loaded at the first need and dropped
        /// once the file is gone, because detectors stay in `mem::DETECTORS` for the life of the process.
        pub fn follow_animals(&mut self) -> Result<bool, String> {
            if !yolox_present() {
                self.yolox = None;
            } else if self.yolox.is_none() {
                self.yolox = Some(yolox().map_err(|e| format!("loading animal model: {e}"))?);
            }
            Ok(self.yolox.is_some())
        }

        /// YuNet faces (score ≥ 0.6), decoded as OpenCV's FaceDetectorYN does.
        // proven: cls, obj, bb and kps are length-checked against n = cls.len() below, so the
        // loop indices are in range; `i` in the eye decode stays below n.
        #[allow(clippy::indexing_slicing)]
        pub fn faces(&mut self, img: &image::RgbImage) -> Result<Vec<Face>, String> {
            let (t, k) = letterbox_bgr(img, 0.0);
            let input = ort::value::Tensor::from_array(([1usize, 3, 640, 640], t))
                .map_err(|e| e.to_string())?;
            let out = self
                .yunet
                .run(ort::inputs!["input" => input])
                .map_err(|e| e.to_string())?;
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            let mut dets = Vec::new();
            for s in [8usize, 16, 32] {
                let get = |n: &str| -> Result<Vec<f32>, String> {
                    Ok(out
                        .get(format!("{n}_{s}").as_str())
                        .ok_or_else(|| format!("face model has no {n}_{s} output"))?
                        .try_extract_tensor::<f32>()
                        .map_err(|e| e.to_string())?
                        .1
                        .to_vec())
                };
                let (cls, obj, bb, kps) = (get("cls")?, get("obj")?, get("bbox")?, get("kps")?);
                let n = cls.len();
                if obj.len() < n || bb.len() < 4 * n || kps.len() < 10 * n {
                    return Err(format!("face model output at stride {s} is too short"));
                }
                let cols = 640 / s;
                for i in 0..cls.len() {
                    let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
                    if score < 0.6 {
                        continue;
                    }
                    let (c, r) = ((i % cols) as f32, (i / cols) as f32);
                    let sf = s as f32;
                    let (cx, cy) = ((c + bb[4 * i]) * sf, (r + bb[4 * i + 1]) * sf);
                    let (w, h) = (bb[4 * i + 2].exp() * sf, bb[4 * i + 3].exp() * sf);
                    let n = |x: f32, y: f32| (x / k / iw, y / k / ih);
                    let (x0, y0) = n(cx - w / 2.0, cy - h / 2.0);
                    let (x1, y1) = n(cx + w / 2.0, cy + h / 2.0);
                    let eye = |j: usize| {
                        n(
                            (kps[10 * i + 2 * j] + c) * sf,
                            (kps[10 * i + 2 * j + 1] + r) * sf,
                        )
                    };
                    dets.push(([x0, y0, x1, y1], score, [eye(0), eye(1)]));
                }
            }
            Ok(nms(dets, 0.3)
                .into_iter()
                .take(50)
                .map(|(bbox, score, eyes)| Face { bbox, score, eyes })
                .collect())
        }

        /// Eye aspect ratio for one face, from Face Mesh on a square crop (1.5× the face box).
        /// None when the mesh doesn't see a face there.
        // proven: t has 256 * 256 * 3 values and the indices (y, x < 256, c < 3) stay inside it.
        #[allow(clippy::indexing_slicing)]
        pub fn ear(&mut self, img: &image::RgbImage, f: &Face) -> Result<Option<f32>, String> {
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            let (cx, cy) = (
                (f.bbox[0] + f.bbox[2]) / 2.0 * iw,
                (f.bbox[1] + f.bbox[3]) / 2.0 * ih,
            );
            let side = 1.5 * ((f.bbox[2] - f.bbox[0]) * iw).max((f.bbox[3] - f.bbox[1]) * ih);
            let (x0, y0) = (cx - side / 2.0, cy - side / 2.0);
            let mut t = vec![0f32; 256 * 256 * 3];
            for y in 0..256 {
                for x in 0..256 {
                    let sx = (x0 + (x as f32 + 0.5) * side / 256.0) as i64;
                    let sy = (y0 + (y as f32 + 0.5) * side / 256.0) as i64;
                    if sx >= 0 && sy >= 0 && (sx as u32) < img.width() && (sy as u32) < img.height()
                    {
                        let p = img.get_pixel(sx as u32, sy as u32);
                        for c in 0..3 {
                            t[(y * 256 + x) * 3 + c] = p[c] as f32 / 255.0;
                        }
                    }
                }
            }
            let input = ort::value::Tensor::from_array(([1usize, 256, 256, 3], t))
                .map_err(|e| e.to_string())?;
            let out = self
                .mesh
                .run(ort::inputs!["input_12" => input])
                .map_err(|e| e.to_string())?;
            let presence = *out
                .get("Identity_1")
                .ok_or("face mesh has no Identity_1 output")?
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?
                .1
                .first()
                .ok_or("face mesh presence output is empty")?;
            if 1.0 / (1.0 + (-presence).exp()) < 0.5 {
                return Ok(None);
            }
            let lm = out
                .get("Identity")
                .ok_or("face mesh has no Identity output")?
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?
                .1
                .to_vec();
            if lm.len() < 478 * 3 {
                return Err(format!(
                    "face mesh gave {} landmarks, expected 478",
                    lm.len() / 3
                ));
            }
            Ok(Some(eye_aspect_ratio(&lm)))
        }

        /// COCO animals (score ≥ 0.5), YOLOX grid decode as in opencv_zoo's demo.
        pub fn animals(&mut self, img: &image::RgbImage) -> Result<Vec<Animal>, String> {
            self.coco(img, &ANIMALS)
        }

        /// YOLOX detections limited to `classes` (COCO id, name).
        // proven: o has at least 85 * ROWS values (checked below), so each row slice
        // o[row * 85..row * 85 + 85] is in range; class ids are below 80 (checked below), so the
        // d[5 + id] reads stay inside the 85-value row.
        #[allow(clippy::indexing_slicing)]
        pub fn coco(
            &mut self,
            img: &image::RgbImage,
            classes: &[(usize, &'static str)],
        ) -> Result<Vec<Animal>, String> {
            let Some(sess) = self.yolox.as_mut() else {
                return Ok(Vec::new());
            };
            let (t, k) = letterbox_bgr(img, 114.0);
            let input = ort::value::Tensor::from_array(([1usize, 3, 640, 640], t))
                .map_err(|e| e.to_string())?;
            let out = sess
                .run(ort::inputs!["images" => input])
                .map_err(|e| e.to_string())?;
            let o = out
                .get("output")
                .ok_or("animal model has no output")?
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?
                .1
                .to_vec();
            // 80² + 40² + 20² grid cells, 85 values each (strides 8, 16, 32 on a 640² input).
            if o.len() < 85 * (80 * 80 + 40 * 40 + 20 * 20) {
                return Err(format!(
                    "animal model output has {} values, too few",
                    o.len()
                ));
            }
            if classes.iter().any(|c| c.0 >= 80) {
                return Err("COCO class ids are below 80".into());
            }
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            let mut dets = Vec::new();
            let mut row = 0usize;
            for s in [8usize, 16, 32] {
                let g = 640 / s;
                for gy in 0..g {
                    for gx in 0..g {
                        let d = &o[row * 85..row * 85 + 85];
                        row += 1;
                        let Some(&(cls, name)) = classes
                            .iter()
                            .max_by(|a, b| d[5 + a.0].total_cmp(&d[5 + b.0]))
                        else {
                            continue;
                        };
                        let score = d[4] * d[5 + cls];
                        if score < 0.5 {
                            continue;
                        }
                        let sf = s as f32;
                        let (cx, cy) = ((d[0] + gx as f32) * sf, (d[1] + gy as f32) * sf);
                        let (w, h) = (d[2].exp() * sf, d[3].exp() * sf);
                        let b = [
                            (cx - w / 2.0) / k / iw,
                            (cy - h / 2.0) / k / ih,
                            (cx + w / 2.0) / k / iw,
                            (cy + h / 2.0) / k / ih,
                        ];
                        dets.push((b, score, name));
                    }
                }
            }
            Ok(nms(dets, 0.45)
                .into_iter()
                .map(|(bbox, score, class)| Animal { bbox, class, score })
                .collect())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn ear_open_vs_closed_and_nms() {
        let mut lm = vec![0f32; 478 * 3];
        let set = |lm: &mut Vec<f32>, i: usize, x: f32, y: f32| {
            lm[3 * i] = x;
            lm[3 * i + 1] = y;
        };
        for (eye, open) in [
            ([33, 160, 158, 133, 153, 144], 3.0),
            ([362, 385, 387, 263, 373, 380], 3.0),
        ] {
            let [p1, p2, p3, p4, p5, p6] = eye;
            set(&mut lm, p1, 0.0, 0.0);
            set(&mut lm, p4, 10.0, 0.0);
            set(&mut lm, p2, 3.0, -open / 2.0);
            set(&mut lm, p6, 3.0, open / 2.0);
            set(&mut lm, p3, 7.0, -open / 2.0);
            set(&mut lm, p5, 7.0, open / 2.0);
        }
        assert!((eye_aspect_ratio(&lm) - 0.3).abs() < 1e-5);
        let v = vec![
            ([0.0, 0.0, 1.0, 1.0], 0.9, 1),
            ([0.05, 0.0, 1.0, 1.0], 0.8, 2),
            ([2.0, 2.0, 3.0, 3.0], 0.7, 3),
        ];
        assert_eq!(
            nms(v, 0.3).iter().map(|d| d.2).collect::<Vec<_>>(),
            vec![1, 3]
        );
    }

    /// S02-A85: for each EXIF orientation the small picture is upright, and a box found on it is the same place on the decode.
    #[test]
    fn s02_a85_boxes_come_back_from_every_orientation() {
        // An upright 60 × 40 scene, bright in one box.
        let (sw, sh) = (60usize, 40usize);
        let bright = |x: usize, y: usize| (12..24).contains(&x) && (4..12).contains(&y);
        let upright_box = [12.0 / 60.0, 4.0 / 40.0, 24.0 / 60.0, 12.0 / 40.0];
        for o in 1..=8u16 {
            // The sensor's picture of the scene, by the EXIF definition: where row 0 and column 0 are.
            let (w, h) = if o >= 5 { (sh, sw) } else { (sw, sh) };
            let px: Vec<[f32; 3]> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let (sx, sy) = match o {
                        2 => (sw - 1 - x, y),
                        3 => (sw - 1 - x, sh - 1 - y),
                        4 => (x, sh - 1 - y),
                        5 => (y, x),
                        6 => (sw - 1 - y, x),
                        7 => (sw - 1 - y, sh - 1 - x),
                        8 => (y, sh - 1 - x),
                        _ => (x, y),
                    };
                    [if bright(sx, sy) { 0.5 } else { 0.0 }; 3]
                })
                .collect();
            let turn = upright_turn(o);
            let img = upright_small(&px, (w, h), turn, 1.0);
            assert_eq!(img.dimensions(), (60, 40), "{o}");
            // The mirrored values stay mirrored left to right, and nothing else.
            let mirrored = matches!(o, 2 | 4 | 5 | 7);
            for (x, y, p) in img.enumerate_pixels() {
                let x = if mirrored { 59 - x } else { x };
                let want = if bright(x as usize, y as usize) {
                    255
                } else {
                    0
                };
                assert_eq!(p.0, [want; 3], "{o}: {x},{y}");
            }
            let [x0, y0, x1, y1] = upright_box;
            let b = if mirrored {
                [1.0 - x1, y0, 1.0 - x0, y1]
            } else {
                upright_box
            };
            let [x0, y0, x1, y1] = to_decode(b, turn);
            let (fw, fh) = (w as f32, h as f32);
            for (i, p) in px.iter().enumerate() {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let inside = (x0 * fw..x1 * fw).contains(&x) && (y0 * fh..y1 * fh).contains(&y);
                assert_eq!(p[0] > 0.0, inside, "{o}: {x},{y}");
            }
        }
    }

    /// S02-A85: small, unsure and much smaller faces are left out.
    #[test]
    fn s02_a85_main_faces() {
        let face = |x: f32, side: f32, score| Face {
            bbox: [x, 0.1, x + side, 0.1 + side],
            score,
            eyes: [(0.0, 0.0); 2],
        };
        let kept = |f: &[Face]| -> Vec<f32> {
            main_boxes(f, (600.0, 600.0)).iter().map(|b| b[0]).collect()
        };
        let all = [
            face(0.1, 0.10, 0.9),
            face(0.3, 0.08, 0.9),
            face(0.4, 0.06, 0.9),
            face(0.5, 0.035, 0.9),
            face(0.7, 0.2, 0.7),
        ];
        assert_eq!(kept(&all), [0.1, 0.3]);
        assert_eq!(kept(&all[3..]), [0.5]);
        assert!(kept(&[face(0.1, 0.02, 0.9)]).is_empty() && kept(&[]).is_empty());
    }
}

/// `RAWFLOW_PREVIEWS="a.jpg b.jpg" cargo test -p rawflow-core --release real_faces -- --ignored --nocapture`
#[cfg(feature = "clip")]
#[test]
#[ignore]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
fn real_faces() {
    let mut d = Detectors::load().unwrap();
    d.follow_animals().unwrap();
    for p in std::env::var("RAWFLOW_PREVIEWS")
        .unwrap()
        .split_whitespace()
    {
        let img = image::open(p).unwrap().to_rgb8();
        let t = std::time::Instant::now();
        let faces = d.faces(&img).unwrap();
        let ears: Vec<_> = faces.iter().map(|f| d.ear(&img, f).unwrap()).collect();
        let a = d.coco(&img, &[(0, "person"), (16, "dog")]).unwrap();
        println!("{p}: {} faces in {:?}", faces.len(), t.elapsed());
        for (f, e) in faces.iter().zip(ears) {
            let px = |v: f32, s: u32| (v * s as f32) as i32;
            println!(
                "  face {:.2} [{} {} {} {}] ear {:?}",
                f.score,
                px(f.bbox[0], img.width()),
                px(f.bbox[1], img.height()),
                px(f.bbox[2], img.width()),
                px(f.bbox[3], img.height()),
                e
            );
        }
        for x in a {
            println!("  {} {:.2} {:?}", x.class, x.score, x.bbox);
        }
    }
}
