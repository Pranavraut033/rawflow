// SPDX-License-Identifier: GPL-3.0-or-later
//! Golden-image tests (P2 exit criterion). A synthetic linear chart is rendered through every
//! bundled preset and a set of single-slider edits; output must match `tests/golden/*.png`
//! within a small tolerance. Regenerate after an intended look change with `RAWFLOW_BLESS=1`.
//! These guard the maths against regressions; whether a look is *good* is judged by the owner
//! on real photos (contact sheet), not here.

mod common;

use rawflow_core::look::{resolve, EditDoc};
use rawflow_core::presets;
use rawflow_core::render::{develop, quantize8};
use std::path::PathBuf;

const W: usize = 256;
const H: usize = 128;

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + v - c, g + v - c, b + v - c]
}

/// Rows: 0–31 grey ramp −6..+4 EV around 0.18 · 32–63 16 hues at sat 0.35 · 64–95 at sat 0.85 ·
/// 96–111 skin tones · 112–127 over-range highlights (1.2–3.0, tinted).
fn chart() -> Vec<[f32; 3]> {
    let mut px = vec![[0.0; 3]; W * H];
    for y in 0..H {
        for x in 0..W {
            let t = x as f32 / (W - 1) as f32;
            px[y * W + x] = match y {
                0..=31 => [0.18 * (t * 10.0 - 6.0).exp2(); 3],
                32..=63 => hsv((x / 16) as f32 * 22.5, 0.35, 0.3),
                64..=95 => hsv((x / 16) as f32 * 22.5, 0.85, 0.3),
                96..=111 => hsv(
                    20.0 + (x / 32) as f32 * 3.0,
                    0.3 + (x / 32) as f32 * 0.05,
                    0.12 + (x / 32) as f32 * 0.06,
                ),
                _ => hsv((x / 32) as f32 * 45.0, 0.2, 1.2 + t * 1.8),
            };
        }
    }
    px
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn check(name: &str, img: &image::RgbImage) -> Result<(), String> {
    let path = golden_dir().join(format!("{name}.png"));
    if std::env::var_os("RAWFLOW_BLESS").is_some() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        img.save(&path).unwrap();
        return Ok(());
    }
    let want = image::open(&path)
        .map_err(|e| format!("{name}: no golden ({e}); run with RAWFLOW_BLESS=1"))?
        .into_rgb8();
    if want.dimensions() != img.dimensions() {
        return Err(format!(
            "{name}: size {:?} vs golden {:?}",
            img.dimensions(),
            want.dimensions()
        ));
    }
    let (mut max, mut sum) = (0u8, 0u64);
    for (a, b) in img.as_raw().iter().zip(want.as_raw()) {
        let d = a.abs_diff(*b);
        max = max.max(d);
        sum += d as u64;
    }
    let mean = sum as f64 / img.as_raw().len() as f64;
    // Tolerance absorbs float/libm differences across machines, not look changes.
    if max > 3 || mean > 0.3 {
        return Err(format!(
            "{name}: differs from golden (max {max}, mean {mean:.3})"
        ));
    }
    Ok(())
}

fn render(preset_id: &str, edits: &[(&str, &str)]) -> image::RgbImage {
    static LOOKS: std::sync::OnceLock<
        std::collections::BTreeMap<String, rawflow_core::render::Look>,
    > = std::sync::OnceLock::new();
    let look = &LOOKS.get_or_init(presets::load_all)[preset_id];
    let mut e = EditDoc::default();
    for (k, v) in edits {
        e.set(k, v).unwrap();
    }
    let p = resolve(&look.preset, &e);
    let mut px = chart();
    let img = quantize8(&develop(
        &mut px,
        W,
        H,
        0.0,
        &p,
        look.lut.as_ref(),
        42,
        None,
        1.0,
    ));
    rawflow_core::render::apply_geometry(img, &p.geometry)
}

const SLIDERS: &[(&str, &str, &str)] = &[
    ("exposure", "exposure_ev", "1"),
    ("temp", "temp", "60"),
    ("tint", "tint", "-60"),
    ("contrast", "contrast", "60"),
    ("skew", "skew", "40"),
    ("highlights", "highlights", "-80"),
    ("shadows", "shadows", "80"),
    ("whites", "whites", "-60"),
    ("blacks", "blacks", "-60"),
    ("saturation", "saturation", "-60"),
    ("vibrance", "vibrance", "80"),
    ("hsl-orange", "hsl.orange.s", "-100"),
    ("hsl-blue", "hsl.blue.h", "60"),
    ("split", "split_tone.shadow_sat", "60"),
    ("clarity", "clarity", "80"),
    ("fade", "fade", "60"),
    ("vignette", "vignette", "-80"),
    ("grain", "grain.amount", "60"),
    ("mono", "monochrome", "true"),
    ("straighten", "straighten", "5"),
    ("crop", "crop", "0.25,0.25,0.5,0.5"),
    ("strength-half", "strength", "0.5"),
];

#[test]
fn golden_presets_and_sliders() {
    let mut failures = Vec::new();
    for id in presets::load_all().keys() {
        if let Err(e) = check(&format!("preset-{id}"), &render(id, &[])) {
            failures.push(e);
        }
    }
    for (name, k, v) in SLIDERS {
        let base = if *name == "strength-half" {
            "teal-amber"
        } else {
            "true-natural"
        };
        if let Err(e) = check(&format!("slider-{name}"), &render(base, &[(k, v)])) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Each slider must actually change the image (catches a stage silently not running).
#[test]
fn every_slider_changes_output() {
    let base = render("true-natural", &[]);
    for (k, v) in [
        ("exposure_ev", "1"),
        ("temp", "60"),
        ("tint", "-60"),
        ("contrast", "60"),
        ("skew", "40"),
        ("highlights", "-80"),
        ("shadows", "80"),
        ("whites", "-60"),
        ("blacks", "-60"),
        ("saturation", "-60"),
        ("vibrance", "80"),
        ("hsl.orange.s", "-100"),
        ("hsl.blue.h", "60"),
        ("split_tone.shadow_sat", "60"),
        ("clarity", "80"),
        ("fade", "60"),
        ("vignette", "-80"),
        ("grain.amount", "60"),
        ("monochrome", "true"),
    ] {
        let img = render("true-natural", &[(k, v)]);
        assert_ne!(img.as_raw(), base.as_raw(), "{k}={v} had no effect");
    }
}

/// Strength 0 must give the plain baseline for any preset (the slider "always works").
#[test]
fn strength_zero_is_neutral() {
    let base = render("true-natural", &[("strength", "0")]);
    let teal = render("teal-amber", &[("strength", "0")]);
    assert_eq!(base.as_raw(), teal.as_raw());
}

fn blake(img: &image::RgbImage) -> String {
    blake3::hash(img.as_raw()).to_hex().to_string()
}

/// S02-A2 / S02 §3.12: the 8-bit output of every v1 golden render, every S01 migration fixture
/// render and two v1 `apply_geometry` cases equals the BLAKE3 recorded from the unmodified v1
/// build (`golden/v1-hashes.json`, never regenerated). The hashes hold for the pinned toolchain
/// on macOS arm64; elsewhere the goldens' tolerance check above is the guard.
#[test]
fn s02_a2_v1_hashes_exact() {
    if !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64")) {
        return common::skip(
            "platform",
            "v1 hashes are for macOS arm64; tolerance goldens apply",
        );
    }
    let file = golden_dir().join("v1-hashes.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let want = doc["hashes"].as_object().unwrap();
    let mut got = std::collections::BTreeMap::new();
    for id in presets::load_all().keys() {
        got.insert(format!("golden/preset-{id}"), blake(&render(id, &[])));
    }
    for (name, k, v) in SLIDERS {
        let base = if *name == "strength-half" {
            "teal-amber"
        } else {
            "true-natural"
        };
        got.insert(
            format!("golden/slider-{name}"),
            blake(&render(base, &[(k, v)])),
        );
    }
    let fx = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut looks = presets::load_all();
    let gs = presets::load_checked(&fx.join("preset-grain-split.json"), &[]).unwrap();
    looks.insert(gs.preset.id.clone(), gs);
    for file in ["edit-p1-flat.json", "edit-empty.json", "edit-v1-full.json"] {
        let e = EditDoc::from_json(&std::fs::read_to_string(fx.join(file)).unwrap()).unwrap();
        for (id, look) in &looks {
            let p = resolve(&look.preset, &e);
            let mut px = chart();
            let img = quantize8(&develop(
                &mut px,
                W,
                H,
                0.0,
                &p,
                look.lut.as_ref(),
                42,
                None,
                1.0,
            ));
            got.insert(format!("fixture/{file}@{id}"), blake(&img));
        }
    }
    let base = render("true-natural", &[]);
    let mut g = rawflow_core::look::Geometry {
        rotate: Some(90),
        ..Default::default()
    };
    got.insert(
        "geometry/rotate90".into(),
        blake(&rawflow_core::render::apply_geometry(base.clone(), &g)),
    );
    g = rawflow_core::look::Geometry {
        crop: Some([0.25, 0.25, 0.5, 0.5]),
        ..Default::default()
    };
    got.insert(
        "geometry/crop-0.25-0.25-0.5-0.5".into(),
        blake(&rawflow_core::render::apply_geometry(base, &g)),
    );
    let mismatched: Vec<&String> = want
        .iter()
        .filter(|(k, v)| got.get(*k).map(String::as_str) != v.as_str())
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        got.len(),
        want.len(),
        "entry count differs from v1-hashes.json"
    );
    assert!(mismatched.is_empty(), "differ from v1: {mismatched:?}");
}
