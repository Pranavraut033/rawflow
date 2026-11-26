// SPDX-License-Identifier: GPL-3.0-or-later
//! P0 spike S5: zero-shot scene tags on embedded ARW previews via open_clip_inference (ONNX Runtime).
//! Usage: clip <dir-with-ARWs> <model-id under ~/.cache/open_clip_rs>
use open_clip_inference::Clip;
use rawler::decoders::RawDecodeParams;
use rawler::rawsource::RawSource;
use std::time::Instant;

const LABELS: [&str; 10] = [
    "sunset",
    "snow",
    "night city",
    "portrait of people",
    "landscape",
    "indoor room",
    "beach",
    "forest",
    "street",
    "food",
];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    let clip = Clip::from_local_id(&a[2]).build().unwrap();
    let t_load = t.elapsed().as_millis();
    let t = Instant::now();
    let prompts: Vec<String> = LABELS.iter().map(|l| format!("a photo of {l}")).collect();
    let text = clip.text.embed_texts(&prompts).unwrap();
    let t_text = t.elapsed().as_millis();
    let mut files: Vec<_> = std::fs::read_dir(&a[1])
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    files.sort();
    let (mut t_prev, mut t_emb) = (0u128, Vec::new());
    let mut counts = std::collections::BTreeMap::new();
    for f in &files {
        let t = Instant::now();
        let src = RawSource::new(f).unwrap();
        let dec = rawler::get_decoder(&src).unwrap();
        let img = dec
            .preview_image(&src, &RawDecodeParams::default())
            .unwrap()
            .unwrap();
        t_prev += t.elapsed().as_millis();
        let t = Instant::now();
        let e = clip.vision.embed_image(&img).unwrap();
        t_emb.push(t.elapsed().as_micros());
        let scores = text.dot(&e);
        let (best, s) =
            scores
                .iter()
                .enumerate()
                .fold((0, f32::MIN), |b, (i, &v)| if v > b.1 { (i, v) } else { b });
        *counts.entry(LABELS[best]).or_insert(0) += 1;
        println!(
            "{}\t{}\t{s:.3}",
            f.file_stem().unwrap().to_string_lossy(),
            LABELS[best]
        );
    }
    t_emb.sort_unstable();
    let total: u128 = t_emb.iter().sum();
    eprintln!("files={} model_load_ms={t_load} text_embed_ms={t_text} preview_total_ms={t_prev} embed_total_ms={} embed_p50_ms={:.1} embed_p95_ms={:.1} top1={counts:?}",
        files.len(), total / 1000, t_emb[t_emb.len() / 2] as f64 / 1000.0, t_emb[t_emb.len() * 95 / 100] as f64 / 1000.0);
}
