// SPDX-License-Identifier: GPL-3.0-or-later
//! Scene detection: CLIP zero-shot on the embedded JPEG preview (SPEC §3 "Dynamic apply" level 2).
//!
//! Model: Xenova/clip-vit-base-patch32 (OpenAI CLIP ViT-B/32, MIT), pinned revision, quantized
//! vision tower only (89 MB). Text embeddings for the fixed scene prompts are precomputed into
//! `presets/scene-embeddings.json` (scripts/embed-scenes.py), so users never need the text model.
//! The model is an opt-in download (SPEC §5a #6); without it `look auto` is rules-only.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::presets::presets_dir;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const MODEL_ID: &str = "clip-vit-b32-6b7c523";
/// Cache key for stored scores: bump when preprocessing or prompts change.
pub const SCORES_KEY: &str = "clip-vit-b32-6b7c523/upright-v2";
pub const MODEL_FILE: &str = "vision_model_quantized.onnx";
pub const MODEL_URL: &str =
    "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/6b7c523703ae26e39be4b03774966f8571c7f523/onnx/vision_model_quantized.onnx";
pub const MODEL_BYTES: u64 = 89_117_001;
pub const MODEL_BLAKE3: &str = "8907414b46eab30c4e974c755bc8c33905c9b9a8f6d9db79c64f9834e09d0be0";
pub const MODEL_LICENSE: &str =
    "MIT (OpenAI CLIP weights; model card at huggingface.co/Xenova/clip-vit-base-patch32)";

/// CLIP logit scale (exp of the trained temperature, 100 for ViT-B/32).
const LOGIT_SCALE: f32 = 100.0;

pub fn model_path() -> PathBuf {
    crate::shoot::data_dir()
        .join("models")
        .join(MODEL_ID)
        .join(MODEL_FILE)
}

pub fn model_present() -> bool {
    std::fs::metadata(model_path()).is_ok_and(|m| m.len() == MODEL_BYTES)
}

#[derive(Deserialize)]
struct EmbeddingsFile {
    embeddings: BTreeMap<String, Vec<f32>>,
}

/// Scene label → normalised text embedding.
pub fn text_embeddings() -> Result<BTreeMap<String, Vec<f32>>, String> {
    let p = presets_dir().join("scene-embeddings.json");
    let f: EmbeddingsFile = serde_json::from_str(
        &std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?,
    )
    .map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(f.embeddings)
}

/// Softmax over labels of `LOGIT_SCALE · cos(image, text)`. Returns label → probability.
pub fn softmax_scores(
    image_emb: &[f32],
    text: &BTreeMap<String, Vec<f32>>,
) -> BTreeMap<String, f32> {
    let n = image_emb
        .iter()
        .map(|x| x * x)
        .sum::<f32>()
        .sqrt()
        .max(1e-12);
    let logits: Vec<(String, f32)> = text
        .iter()
        .map(|(k, t)| {
            (
                k.clone(),
                LOGIT_SCALE * t.iter().zip(image_emb).map(|(a, b)| a * b).sum::<f32>() / n,
            )
        })
        .collect();
    let mx = logits.iter().map(|x| x.1).fold(f32::MIN, f32::max);
    let z: f32 = logits.iter().map(|x| (x.1 - mx).exp()).sum();
    logits
        .into_iter()
        .map(|(k, l)| (k, (l - mx).exp() / z))
        .collect()
}

/// The confident scene, or None. Top probability must reach `min_p` and beat the runner-up by
/// `min_margin` (P0 showed forced top-1 gives confident nonsense, e.g. "snow" for kites).
pub fn pick(scores: &BTreeMap<String, f32>, min_p: f32, min_margin: f32) -> Option<(String, f32)> {
    let mut v: Vec<(&String, &f32)> = scores.iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(a.1));
    let (top, p) = v.first()?;
    let second = v.get(1).map_or(0.0, |x| *x.1);
    (**p >= min_p && **p - second >= min_margin).then(|| ((*top).clone(), **p))
}

/// CLIP preprocessing: shortest edge → 224 (bicubic), centre crop 224², normalise, CHW.
// proven: out has 3 * 224 * 224 values and the loops keep c < 3 and y, x < 224; the crop origin
// (rw - 224) / 2 with rw >= 224 keeps every pixel read inside r.
#[allow(clippy::indexing_slicing)]
pub fn preprocess(img: &image::DynamicImage) -> Vec<f32> {
    const MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
    const STD: [f32; 3] = [0.268_629_54, 0.261_302_6, 0.275_777_1];
    let (w, h) = (img.width() as f32, img.height() as f32);
    let k = 224.0 / w.min(h);
    let (rw, rh) = (
        (w * k).round().max(224.0) as u32,
        (h * k).round().max(224.0) as u32,
    );
    let r = img
        .resize_exact(rw, rh, image::imageops::FilterType::CatmullRom)
        .to_rgb8();
    let (x0, y0) = ((rw - 224) / 2, (rh - 224) / 2);
    let mut out = vec![0f32; 3 * 224 * 224];
    for y in 0..224 {
        for x in 0..224 {
            let p = r.get_pixel(x0 + x, y0 + y);
            for c in 0..3 {
                out[c * 224 * 224 + (y * 224 + x) as usize] =
                    (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
            }
        }
    }
    out
}

#[cfg(feature = "clip")]
pub struct SceneModel {
    session: ort::session::Session,
    text: BTreeMap<String, Vec<f32>>,
}

#[cfg(feature = "clip")]
impl SceneModel {
    pub fn load() -> Result<Self, String> {
        if !model_present() {
            return Err(format!(
                "scene model not downloaded; run `rawflow models fetch clip` ({} MB)",
                MODEL_BYTES / 1_000_000
            ));
        }
        let env = ort_env()?;
        let session = ort::session::Session::builder(env)
            .and_then(|mut b| b.commit_from_file(model_path()))
            .map_err(|e| format!("loading scene model: {e}"))?;
        Ok(Self {
            session,
            text: text_embeddings()?,
        })
    }

    /// Label → probability for one image (normally the embedded preview).
    pub fn scores(&mut self, img: &image::DynamicImage) -> Result<BTreeMap<String, f32>, String> {
        let input = ort::value::Tensor::from_array(([1usize, 3, 224, 224], preprocess(img)))
            .map_err(|e| e.to_string())?;
        let out = self
            .session
            .run(ort::inputs!["pixel_values" => input])
            .map_err(|e| e.to_string())?;
        let (_, emb) = out
            .get("image_embeds")
            .ok_or("scene model has no image_embeds output")?
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        Ok(softmax_scores(emb, &self.text))
    }
}

/// The one ONNX Runtime environment this process may have (scene + subject models share it).
#[cfg(feature = "clip")]
pub(crate) fn ort_env() -> Result<&'static ort::environment::Environment, String> {
    static ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
        std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        ort::init()
            .with_name("rawflow")
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| format!("ONNX Runtime: {e}"))
}

/// Download the pinned scene model, verifying size and BLAKE3 before it is used.
#[cfg(feature = "clip")]
pub fn fetch() -> Result<PathBuf, String> {
    fetch_model(MODEL_URL, MODEL_BYTES, MODEL_BLAKE3, &model_path())
}

/// Download `url` to `dst` via a temp file; keep it only if size and BLAKE3 match.
#[cfg(feature = "clip")]
pub fn fetch_model(
    url: &str,
    bytes: u64,
    blake3_hex: &str,
    dst: &std::path::Path,
) -> Result<PathBuf, String> {
    use std::io::{Read, Write};
    if std::fs::metadata(dst).is_ok_and(|m| m.len() == bytes)
        && crate::shoot::hash_file(dst).map_err(|e| e.to_string())? == blake3_hex
    {
        return Ok(dst.to_path_buf());
    }
    let parent = dst
        .parent()
        .ok_or_else(|| format!("{} has no folder", dst.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let tmp = dst.with_extension("part");
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let mut r = resp.into_body().into_reader();
    let mut w = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut h = blake3::Hasher::new();
    let (mut buf, mut n) = (vec![0u8; 1 << 20], 0u64);
    loop {
        let k = r.read(&mut buf).map_err(|e| e.to_string())?;
        if k == 0 {
            break;
        }
        let chunk = buf
            .get(..k)
            .ok_or("download reader returned more bytes than the buffer holds")?;
        h.update(chunk);
        w.write_all(chunk).map_err(|e| e.to_string())?;
        n += k as u64;
    }
    drop(w);
    if n != bytes || h.finalize().to_hex().as_str() != blake3_hex {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("downloaded model failed verification ({n} bytes)"));
    }
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    Ok(dst.to_path_buf())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn pick_needs_confidence_and_margin() {
        let s = |v: &[(&str, f32)]| {
            v.iter()
                .map(|(k, p)| (k.to_string(), *p))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(
            pick(&s(&[("sunset", 0.7), ("beach", 0.2)]), 0.4, 0.15),
            Some(("sunset".into(), 0.7))
        );
        assert_eq!(
            pick(&s(&[("snow", 0.35), ("sky", 0.3)]), 0.3, 0.15),
            None,
            "too close to runner-up"
        );
        assert_eq!(
            pick(&s(&[("snow", 0.25), ("sky", 0.05)]), 0.4, 0.15),
            None,
            "not confident"
        );
    }

    #[test]
    fn softmax_prefers_matching_text_and_sums_to_one() {
        let text: BTreeMap<String, Vec<f32>> = [
            ("a".to_string(), vec![1.0, 0.0]),
            ("b".to_string(), vec![0.0, 1.0]),
        ]
        .into();
        let s = softmax_scores(&[0.9, 0.1], &text);
        assert!(s["a"] > s["b"]);
        assert!((s.values().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn bundled_embeddings_cover_bundled_scenes() {
        let e = text_embeddings().unwrap();
        let scenes: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(presets_dir().join("scenes.json")).unwrap(),
        )
        .unwrap();
        let labels: Vec<&String> = scenes["scenes"].as_object().unwrap().keys().collect();
        assert_eq!(labels.len(), e.len());
        assert!(labels
            .iter()
            .all(|l| e.get(*l).is_some_and(|v| v.len() == 512)));
    }
}
