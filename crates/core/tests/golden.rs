// SPDX-License-Identifier: GPL-3.0-or-later
//! Golden-image tests (P2 exit criterion). A synthetic linear chart is rendered through every
//! bundled preset and a set of single-slider edits; output must match `tests/golden/*.png`
//! within a small tolerance. Regenerate after an intended look change with `RAWFLOW_BLESS=1`.
//! These guard the maths against regressions; whether a look is *good* is judged by the owner
//! on real photos (contact sheet), not here.
#![allow(clippy::type_complexity)]

mod common;

use rawflow_core::edit::{resolve, EditDoc, Loaded};
use rawflow_core::presets;
use rawflow_core::render::{develop, quantize8};
use std::io::Write;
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
        if let Ok(old) = image::open(&path) {
            // Old-vs-new per channel (0..255), to stderr directly: the test harness does not capture it.
            let old = old.into_rgb8();
            if old.as_raw() == img.as_raw() {
                return Ok(()); // unchanged: leave the file alone
            }
            // Only goldens that change by design may be re-blessed: stage 5 (straighten), and
            // `nr` with the presets that set it (wavelet `nr`, `PIPELINE_VERSION` 5).
            let by_design = name.ends_with("straighten")
                || name.starts_with("nr_")
                || name == "preset-candlelight";
            if old.dimensions() == img.dimensions() {
                let (mut max, mut sum) = ([0u8; 3], [0u64; 3]);
                for (a, b) in img.pixels().zip(old.pixels()) {
                    for (((m, s), x), y) in max.iter_mut().zip(&mut sum).zip(a.0).zip(b.0) {
                        let d = x.abs_diff(y);
                        *m = (*m).max(d);
                        *s += d as u64;
                    }
                }
                let n = (img.width() * img.height()) as f64;
                let mean = sum.map(|s| s as f64 / n);
                let _ = writeln!(
                    std::io::stderr(),
                    "BLESS {name}: old-vs-new max {max:?} mean [{:.4}, {:.4}, {:.4}]",
                    mean[0],
                    mean[1],
                    mean[2]
                );
            } else {
                let _ = writeln!(std::io::stderr(), "BLESS {name}: size changed");
            }
            if !by_design {
                return Err(format!(
                    "{name}: would change a golden that must not change"
                ));
            }
        }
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

/// The `develop` frame of `chart` under the preset and edits, with the resolved params.
fn developed(
    preset_id: &str,
    edits: &[(&str, &str)],
) -> (rawflow_core::look::Params, rawflow_core::render::Frame32) {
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
    let f = develop(&mut px, W, H, 0.0, &p, look.lut.as_ref(), 42, None, 1.0);
    (p, f)
}

/// The v1 path: quantise, then the 8-bit `apply_geometry` (what `v1-hashes.json` records).
fn render(preset_id: &str, edits: &[(&str, &str)]) -> image::RgbImage {
    let (p, f) = developed(preset_id, edits);
    rawflow_core::render::apply_geometry(
        quantize8(&f),
        &rawflow_core::look::Geometry::from(&p.geometry),
    )
}

/// The float stage-5 path (S02 §3.9): `geometry::apply` on the frame, then quantise.
fn render_f(preset_id: &str, edits: &[(&str, &str)]) -> image::RgbImage {
    let (p, f) = developed(preset_id, edits);
    quantize8(&rawflow_core::geometry::apply(f, &p.geometry, 1, None))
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
    set_exact_math(true); // goldens are blessed on the formulas
    let mut failures = Vec::new();
    for id in presets::load_all().keys() {
        if let Err(e) = check(&format!("preset-{id}"), &render_f(id, &[])) {
            failures.push(e);
        }
    }
    for (name, k, v) in SLIDERS {
        let base = if *name == "strength-half" {
            "teal-amber"
        } else {
            "true-natural"
        };
        if let Err(e) = check(&format!("slider-{name}"), &render_f(base, &[(k, v)])) {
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
    rawflow_core::render::set_exact_math(true); // two renders compared byte for byte: one mode throughout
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
    rawflow_core::render::set_exact_math(true);
    let file = golden_dir().join("v1-hashes.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let want = doc["hashes"].as_object().unwrap();
    let mut got = std::collections::BTreeMap::new();
    // Only the presets v1 shipped have v1 hashes; the Phase 5 catalogue has its own goldens (S06-A47).
    let mut looks = presets::load_all();
    looks.retain(|id, _| want.contains_key(&format!("golden/preset-{id}")));
    for id in looks.keys() {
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
    let gs = presets::load_checked(&fx.join("preset-grain-split.json"), &[]).unwrap();
    looks.insert(gs.preset.id.clone(), gs);
    for file in ["edit-p1-flat.json", "edit-empty.json", "edit-v1-full.json"] {
        // The v1 and flat fixtures are read (and migrated) as v2 documents; the pixels must not move.
        let Loaded::Current(e) =
            EditDoc::parse(&std::fs::read_to_string(fx.join(file)).unwrap()).unwrap()
        else {
            panic!("{file}: newer");
        };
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

/// S02-A51 / A2 (W9), on every platform: float stage 5 on the `develop` frame then `quantize8` equals v1's
/// 8-bit `apply_geometry` of the quantised frame, byte for byte, for the identity, rotate 90 and crop
/// (whole-pixel moves). Both sides come from the same frame in the same run: no recorded hash, no skip.
#[test]
fn s02_a51_float_whole_pixel_moves_equal_v1_apply_geometry() {
    set_exact_math(true);
    let (_, frame) = developed("true-natural", &[]);
    let v1_img = quantize8(&frame);
    for (name, g) in [
        ("identity", rawflow_core::geometry::Geometry::default()),
        (
            "rotate90",
            rawflow_core::geometry::Geometry {
                rotate: 90,
                ..Default::default()
            },
        ),
        (
            "crop",
            rawflow_core::geometry::Geometry {
                crop: [0.25, 0.25, 0.5, 0.5],
                ..Default::default()
            },
        ),
    ] {
        let float = quantize8(&rawflow_core::geometry::apply(frame.clone(), &g, 1, None));
        let v1 = rawflow_core::render::apply_geometry(
            v1_img.clone(),
            &rawflow_core::look::Geometry::from(&g),
        );
        assert_eq!(float.dimensions(), v1.dimensions(), "{name}");
        assert!(
            float.as_raw() == v1.as_raw(),
            "{name}: bytes differ from v1"
        );
    }
}

// ---------- S02 new ops (stages 1–4, Phase 2) ----------

use rawflow_core::edit;
use rawflow_core::render::{set_exact_math, srgb_encode};

/// `chart` with multiplicative noise, plus a 1-pixel grey line every 16 px (S02 §3.12).
fn detail_chart() -> Vec<[f32; 3]> {
    let mut s: u32 = 1;
    let mut px = chart();
    for (i, p) in px.iter_mut().enumerate() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.1;
        *p = p.map(|c| c * (1.0 + n));
        if (i % W).is_multiple_of(16) {
            *p = [0.9; 3];
        }
    }
    px
}

/// `chart` with independent multiplicative noise per channel (colour noise too), plus the grey
/// lines of `detail_chart`: the source of the `nr` goldens (S02 §3.12).
fn noisy_chart() -> Vec<[f32; 3]> {
    let mut s: u32 = 3;
    let mut px = chart();
    for (i, p) in px.iter_mut().enumerate() {
        *p = p.map(|c| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            c * (1.0 + ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.2)
        });
        if (i % W).is_multiple_of(16) {
            *p = [0.9; 3];
        }
    }
    px
}

/// The chart a detail golden renders: `noisy_chart` for `nr`, else `detail_chart`.
fn detail_source(name: &str) -> Vec<[f32; 3]> {
    if name.starts_with("nr_") {
        noisy_chart()
    } else {
        detail_chart()
    }
}

fn looks() -> &'static std::collections::BTreeMap<String, rawflow_core::render::Look> {
    static LOOKS: std::sync::OnceLock<
        std::collections::BTreeMap<String, rawflow_core::render::Look>,
    > = std::sync::OnceLock::new();
    LOOKS.get_or_init(presets::load_all)
}

fn doc_of(edits: &[(&str, &str)]) -> edit::EditDoc {
    let mut d = edit::EditDoc::default();
    for (k, v) in edits {
        d.set(k, v).unwrap();
    }
    d
}

/// `develop` + `quantize8` of `px` (a `W × H` chart) under `true-natural` and the v2 `edits`.
fn render2(px: Vec<[f32; 3]>, edits: &[(&str, &str)]) -> image::RgbImage {
    let look = &looks()["true-natural"];
    let p = edit::resolve(&look.preset, &doc_of(edits));
    let mut px = px;
    let f = develop(&mut px, W, H, 0.0, &p, look.lut.as_ref(), 42, None, 1.0);
    let knots = rawflow_core::lens::in_use(None, &p, (W, H));
    quantize8(&rawflow_core::geometry::apply(
        f,
        &p.geometry,
        1,
        knots.as_deref(),
    ))
}

fn max_diff(a: &image::RgbImage, b: &image::RgbImage) -> u8 {
    a.as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

const CURVE_LUMA: &[(&str, &str)] = &[("curve.luma", "0,0;0.25,0.18;0.75,0.82;1,1")];
const CURVE_LIFT: &[(&str, &str)] = &[("curve.luma", "0,0.1;1,1")];
const CURVE_RGB: &[(&str, &str)] = &[
    ("curve.r", "0,0;0.5,0.6;1,1"),
    ("curve.g", "0,0.05;1,1"),
    ("curve.b", "0,0;1,0.8"),
];
const TONE_LIMIT: &[(&str, &str)] = &[("shadows", "100"), ("highlights", "-100")];
const GRADING: &[(&str, &str)] = &[
    ("split_tone.shadow_hue", "220"),
    ("split_tone.shadow_sat", "50"),
    ("split_tone.midtone_hue", "120"),
    ("split_tone.midtone_sat", "60"),
    ("split_tone.highlight_hue", "40"),
    ("split_tone.highlight_sat", "50"),
    ("split_tone.balance", "20"),
];
const BW_MIX: &[(&str, &str)] = &[
    ("monochrome", "true"),
    ("hsl.red.l", "80"),
    ("hsl.blue.l", "-80"),
];
const DISTORTION: &[(&str, &str)] = &[("optics.distortion_amount", "80")];
const WB_PICK: &[(&str, &str)] = &[("basic.wb_pick", "1.4,0.8")];
const FLIP_H: &[(&str, &str)] = &[("geometry.flip_h", "true")];
const FLIP_V: &[(&str, &str)] = &[("geometry.flip_v", "true")];
const NR_LUMA: &[(&str, &str)] = &[("detail.nr.luma", "70")];
const NR_COLOR: &[(&str, &str)] = &[("detail.nr.color", "80")];
// Detail 0: the finest luma level is shrunk at full weight.
const NR_DETAIL: &[(&str, &str)] = &[("detail.nr.luma", "70"), ("detail.nr.detail", "0")];
const DEHAZE: &[(&str, &str)] = &[("detail.dehaze", "70")];
const SHARPEN: &[(&str, &str)] = &[("detail.sharpen.amount", "80")];
const SHARPEN_MASKING: &[(&str, &str)] = &[
    ("detail.sharpen.amount", "80"),
    ("detail.sharpen.masking", "50"),
];

/// Name, edits, and whether it renders `detail_chart` (else `chart`).
const NEW_GOLDENS: &[(&str, &[(&str, &str)], bool)] = &[
    ("curve_luma", CURVE_LUMA, false),
    ("curve_luma_lift", CURVE_LIFT, false),
    ("curve_rgb", CURVE_RGB, false),
    ("flip_h", FLIP_H, false),
    ("flip_v", FLIP_V, false),
    ("wb_pick", WB_PICK, false),
    ("tone_limit", TONE_LIMIT, false),
    ("grading", GRADING, false),
    ("bw_mix", BW_MIX, false),
    ("distortion", DISTORTION, false),
    ("nr_luma", NR_LUMA, true),
    ("nr_color", NR_COLOR, true),
    ("nr_detail", NR_DETAIL, true),
    ("dehaze", DEHAZE, false),
    ("sharpen", SHARPEN, true),
    ("sharpen_masking", SHARPEN_MASKING, true),
];

fn new_golden(name: &str) -> image::RgbImage {
    let (_, edits, detail) = NEW_GOLDENS.iter().find(|g| g.0 == name).unwrap();
    render2(
        if *detail {
            detail_source(name)
        } else {
            chart()
        },
        edits,
    )
}

/// S02-A83: the crop is a fixed part of the frame the lens step fills: manual distortion moves the picture under it.
#[test]
fn s02_a83_crop_stays_in_the_corrected_frame() {
    let crop = [("geometry.crop", "0.5,0.25,0.25,0.5")];
    for amount in ["-100", "80"] {
        let bent = [("optics.distortion_amount", amount)];
        let whole = render2(chart(), &bent);
        let (w, h) = (W as u32, H as u32);
        let want = image::imageops::crop_imm(&whole, w / 2, h / 4, w / 4, h / 2).to_image();
        let got = render2(chart(), &[bent[0], crop[0]]);
        assert!(got == want, "{amount}");
        assert!(got != render2(chart(), &crop), "{amount} moves nothing");
    }
}

/// S02 §3.12 / A27 / A31 / A67 (`tone_limit`) / A81 (`grading`) / A82 (`bw_mix`) / A83 (`distortion`): the new ops' goldens, each differing from the neutral render (detail ones by max > 3).
#[test]
fn s02_a27_goldens_new_ops() {
    set_exact_math(true);
    let mut failures = Vec::new();
    for (name, _, detail) in NEW_GOLDENS {
        let img = new_golden(name);
        if let Err(e) = check(name, &img) {
            failures.push(e);
        }
        let base = &render2(
            if *detail {
                detail_source(name)
            } else {
                chart()
            },
            &[],
        );
        let d = max_diff(&img, base);
        if *detail && d <= 3 {
            failures.push(format!(
                "{name}: differs from the neutral render by only {d}"
            ));
        }
        assert_ne!(img.as_raw(), base.as_raw(), "{name} had no effect");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// S02-A84: a clone spot over the ramps and the colour patches, copied from another patch without any correction.
#[test]
fn s02_a84_golden_clone() {
    set_exact_math(true);
    let mut px = chart();
    let spot = edit::Spot {
        kind: edit::SpotKind::Clone,
        x: 0.25,
        y: 0.4,
        r: 0.1,
        feather: 0.3,
        sx: Some(0.75),
        sy: Some(0.6),
    };
    rawflow_core::retouch::apply(&mut px, W, H, &[spot]);
    let img = render2(px, &[]);
    assert!(max_diff(&img, &render2(chart(), &[])) > 3);
    check("clone", &img).unwrap();
}

/// Eight colours of light, each a band whose exposure runs from black to 4 times the green clip point of the sensor,
/// decoded at a daylight white balance.
fn blown_ramps() -> rawflow_core::render::Linear {
    let wb = [2.672, 1.0, 1.859];
    let light = [
        [1.0, 1.0, 1.0],
        [0.20, 0.45, 1.0], // evening sky
        [0.45, 0.70, 1.0], // sky
        [0.80, 0.90, 1.0], // pale sky
        [1.0, 0.70, 0.55], // skin
        [1.0, 0.55, 0.15], // lamp
        [0.45, 1.0, 0.30], // leaves in the sun
        [1.0, 0.25, 0.20], // red flower
    ];
    let cam: Vec<[f32; 3]> = (0..W * H)
        .map(|i| {
            let e = 4.0 * (i % W) as f32 / (W - 1) as f32;
            let c = light[i / W * light.len() / H];
            [0, 1, 2].map(|k| (c[k] * e / wb[k]).min(1.0))
        })
        .collect();
    let raw = common::raw_row(&cam, wb, true);
    let lin = rawflow_core::render::linear_from_raw(&raw).unwrap();
    rawflow_core::render::Linear { w: W, h: H, ..lin }
}

/// S02-A67: the highlight rebuild of the decode, and its second run under a `wb_preset`, as goldens: a RAW through
/// clipping as shot and at Tungsten.
#[test]
fn s02_a67_goldens_blown_highlights() {
    set_exact_math(true);
    let (lin, look) = (blown_ramps(), &looks()["true-natural"]);
    let render = |wb| {
        let doc = doc_of(&[("basic.wb_preset", wb)]);
        quantize8(&rawflow_core::render::frame_from_linear(lin.clone(), look, &doc, 42).0)
    };
    let (shot, tungsten) = (render("as_shot"), render("tungsten"));
    assert!(max_diff(&shot, &tungsten) > 3, "the preset did nothing");
    let failures: Vec<String> = [("blown_as_shot", &shot), ("blown_tungsten", &tungsten)]
        .into_iter()
        .filter_map(|(name, img)| check(name, img).err())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// S02-A72: each kind of mask on the chart as a non-RAW, as goldens.
#[test]
fn s02_a72_goldens_masks() {
    set_exact_math(true);
    let look = &looks()["true-natural"];
    let lin = rawflow_core::render::Linear {
        px: chart(),
        w: W,
        h: H,
        orientation: 1,
        raw: false,
        knots: None,
        cam: None,
    };
    let render = |mask: &str| {
        let json = format!(r#"{{"v":3,"ops":[{{"local":{{"masks":[{mask}]}}}}]}}"#);
        let Loaded::Current(doc) = EditDoc::parse(&json).unwrap() else {
            panic!("newer");
        };
        quantize8(&rawflow_core::render::frame_from_linear(lin.clone(), look, &doc, 42).0)
    };
    let plain = render("");
    let all = r#""parts":[{"shape":{"linear":{"x0":1.5,"y0":0,"x1":2,"y1":0}}}]"#;
    let disc = |x: f64| {
        format!(r#"{{"radial":{{"x":{x},"y":0.25,"rx":0.25,"ry":0.12,"angle":20,"feather":0.4}}}}"#)
    };
    let cases = [
        (
            "mask_linear",
            r#"{"parts":[{"shape":{"linear":{"x0":0.2,"y0":0.1,"x1":0.8,"y1":0.9}}}],
                "adjust":{"exposure_ev":-1.5,"temp":-60}}"#
                .to_string(),
        ),
        (
            "mask_radial",
            format!(
                r#"{{"parts":[{{"shape":{}}}],"amount":0.8,
                    "adjust":{{"contrast":80,"tint":50,"saturation":60}}}}"#,
                disc(0.5)
            ),
        ),
        (
            "mask_brush",
            r#"{"parts":[{"shape":{"brush":{"strokes":[
                {"r":0.08,"soft":0.5,"pts":[400,800,2000,3200,3700,700]},
                {"r":0.05,"soft":0.3,"erase":true,"pts":[1200,2048,3000,2048]}]}}}],
                "adjust":{"exposure_ev":2,"saturation":-100}}"#
                .to_string(),
        ),
        (
            "mask_luma",
            format!(
                r#"{{{all},"range":{{"luma":[0.5,0.7,1,1]}},"adjust":{{"highlights":-100,"whites":-60}}}}"#
            ),
        ),
        (
            "mask_colour",
            format!(
                r#"{{{all},"range":{{"colour":{{"hue":220,"width":30,"soft":25}}}},
                    "adjust":{{"saturation":-100,"exposure_ev":-1}}}}"#
            ),
        ),
        (
            "mask_subtract",
            format!(
                r#"{{"parts":[{{"shape":{}}},{{"op":"subtract","shape":{}}}],"invert":true,
                    "adjust":{{"shadows":100,"blacks":60}}}}"#,
                disc(0.4),
                disc(0.6)
            ),
        ),
    ];
    let mut failures = Vec::new();
    for (name, mask) in &cases {
        let img = render(mask);
        assert!(max_diff(&img, &plain) > 3, "{name} had no effect");
        failures.extend(check(name, &img).err());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// S02-A21: the full export of a PNG of the chart, each v1 single-slider edit.
#[test]
fn s02_a21_goldens_nonraw() {
    set_exact_math(true);
    let dir = common::tmp_dir("nonraw");
    let png = dir.join("chart.png");
    let q = |c: f32| (srgb_encode(c.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
    image::RgbImage::from_fn(W as u32, H as u32, |x, y| {
        image::Rgb(chart()[y as usize * W + x as usize].map(q))
    })
    .save(&png)
    .unwrap();
    let mut failures = Vec::new();
    for (name, k, v) in SLIDERS {
        let base = if *name == "strength-half" {
            "teal-amber"
        } else {
            "true-natural"
        };
        let out = dir.join(format!("{name}.jpg"));
        rawflow_core::render::render(&png, &looks()[base], &doc_of(&[(k, v)]), &out, None, 42)
            .unwrap();
        let img = image::open(&out).unwrap().into_rgb8();
        if let Err(e) = check(&format!("nonraw_{name}"), &img) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// S02-A51: `flip_h` only equals v1's 8-bit render mirrored with `flip_horizontal`; `flip_v` likewise.
#[test]
fn s02_a51_flips_equal_v1_mirrored() {
    set_exact_math(true);
    let base = render("true-natural", &[]);
    // `render2` resolves through the v2 document (the v1 `look::EditDoc` has no flips).
    let h = render2(chart(), FLIP_H);
    assert_eq!(h.as_raw(), image::imageops::flip_horizontal(&base).as_raw());
    let v = render2(chart(), FLIP_V);
    assert_eq!(v.as_raw(), image::imageops::flip_vertical(&base).as_raw());
}

/// S02-A52: with straighten 5° the float stage-5 output is not v1's `apply_geometry` output (one
/// resample before quantising, not two after); its golden is `slider-straighten`. Prints the difference.
#[test]
fn s02_a52_straighten_differs_from_v1() {
    set_exact_math(true);
    let new = render_f("true-natural", &[("straighten", "5")]);
    let v1 = render("true-natural", &[("straighten", "5")]);
    assert_eq!(new.dimensions(), v1.dimensions());
    assert_ne!(new.as_raw(), v1.as_raw());
    let (mut max, mut sum) = ([0u8; 3], [0u64; 3]);
    for (a, b) in new.pixels().zip(v1.pixels()) {
        for (((m, s), x), y) in max.iter_mut().zip(&mut sum).zip(a.0).zip(b.0) {
            let d = x.abs_diff(y);
            *m = (*m).max(d);
            *s += d as u64;
        }
    }
    let n = (new.width() * new.height()) as f64;
    println!(
        "S02-A52 straighten 5, float vs v1 apply_geometry: max {max:?} mean [{:.4}, {:.4}, {:.4}] (0..255)",
        sum[0] as f64 / n,
        sum[1] as f64 / n,
        sum[2] as f64 / n
    );
}

fn dev(p: &rawflow_core::look::Params, px: Vec<[f32; 3]>, scale: f32) -> image::RgbImage {
    let mut px = px;
    quantize8(&develop(&mut px, W, H, 0.0, p, None, 42, None, scale))
}

fn params(f: impl FnOnce(&mut rawflow_core::look::Params)) -> rawflow_core::look::Params {
    let mut p = rawflow_core::look::Params::default();
    f(&mut p);
    p
}

/// S02-A3: `Params` with every new field written out at a neutral value renders as `Params::default()`;
/// and each new op at its own neutral value changes no byte.
#[test]
fn s02_a3_neutral_params_change_nothing() {
    set_exact_math(true);
    use rawflow_core::look::{AutoWb, Curves, Params};
    let explicit = Params {
        exposure_target_ev: 0.0,
        auto_wb: AutoWb::default(),
        exposure_ev: 0.0,
        temp: 0.0,
        tint: 0.0,
        contrast: 0.0,
        skew: 0.0,
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        saturation: 0.0,
        vibrance: 0.0,
        hsl: [[0.0; 3]; 8],
        split: [0.0; 7],
        clarity: 0.0,
        clarity_edge_aware: false,
        fade: 0.0,
        vignette: 0.0,
        grain_amount: 0.0,
        grain_size: 0.0,
        mono: 0.0,
        lut_strength: 0.0,
        geometry: rawflow_core::geometry::Geometry::default(),
        wb_cam: None,
        wb_auto: None,
        subject_lift: 0.0,
        nr_luma: 0.0,
        nr_color: 0.0,
        nr_detail: 50.0,
        nr_sigma: None,
        dehaze: 0.0,
        haze: None,
        sharpen_amount: 0.0,
        sharpen_radius: 3.0,
        sharpen_masking: 100.0,
        wb_pick: [1.0, 1.0],
        curves_preset: Curves {
            luma: vec![[0.0, 0.0], [1.0, 1.0]],
            r: vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]],
            ..Default::default()
        },
        curves_photo: Curves {
            g: vec![[0.0, 0.0], [1.0, 1.0]],
            b: vec![[0.0, 0.0], [1.0, 1.0]],
            ..Default::default()
        },
        distortion: true,
        distortion_amount: 0.0,
        wb_preset: rawflow_core::render::WbPreset::AsShot,
        retouch: Vec::new(),
        local: Vec::new(),
        local_layers: Vec::new(),
    };
    let base = dev(&Params::default(), detail_chart(), 1.0);
    assert_eq!(dev(&explicit, detail_chart(), 1.0).as_raw(), base.as_raw());
    // One op at a time, through the document (explicit neutral values).
    for edits in [
        &[("curve.luma", "0,0;1,1"), ("curve.r", "0,0;0.5,0.5;1,1")][..],
        &[("detail.nr.luma", "0"), ("detail.nr.color", "0")],
        &[
            ("detail.sharpen.amount", "0"),
            ("detail.sharpen.masking", "80"),
        ],
        &[("basic.wb_pick", "1,1"), ("basic.wb_preset", "as_shot")],
        &[
            ("optics.distortion", "true"),
            ("optics.distortion_amount", "0"),
        ],
    ] {
        assert_eq!(
            render2(detail_chart(), edits).as_raw(),
            render2(detail_chart(), &[]).as_raw(),
            "{edits:?}"
        );
    }
}

/// S02-A81: at balance 0 the weights of shadows, midtones and highlights sum to 1, so one colour in all three shifts
/// every pixel by the same amount; a midtone hue without strength changes no byte.
#[test]
fn s02_a81_grading_weights_sum_to_one() {
    set_exact_math(true);
    let frame = |split: [f32; 7]| {
        let p = params(|p| p.split = split);
        develop(&mut chart(), W, H, 0.0, &p, None, 42, None, 1.0)
    };
    let (plain, all) = (
        frame([0.0; 7]),
        frame([200.0, 60.0, 200.0, 60.0, 200.0, 60.0, 0.0]),
    );
    let shift = |i: usize| [0, 1, 2].map(|c| all.px[i][c] - plain.px[i][c]);
    let first = shift(0);
    assert!(first.iter().any(|d| d.abs() > 0.02), "{first:?}");
    for i in 0..plain.px.len() {
        let d = shift(i);
        for c in 0..3 {
            assert!(
                (d[c] - first[c]).abs() < 1e-6,
                "pixel {i}: {d:?}, {first:?}"
            );
        }
    }
    let old = [220.0, 40.0, 0.0, 0.0, 40.0, 30.0, -20.0];
    let mut hue = old;
    hue[2] = 120.0;
    assert_eq!(frame(hue).px, frame(old).px);
}

/// S02-A82: the black and white mix is the mixer's Luminance under Black and white: the picture stays grey, a colour of
/// its own gets lighter or darker, and Luminance 0 is plain black and white, byte for byte.
#[test]
fn s02_a82_black_and_white_mix() {
    set_exact_math(true);
    let shot = |edits: &[(&str, &str)]| {
        render2(vec![[0.1, 0.1, 0.6]; W * H], edits)
            .get_pixel(0, 0)
            .0
    };
    let plain = shot(&[("monochrome", "true")]);
    let mixed = |l: &str| shot(&[("monochrome", "true"), ("hsl.blue.l", l)]);
    assert_eq!(mixed("0"), plain);
    let (dark, light) = (mixed("-80"), mixed("80"));
    assert!(
        dark[0] + 10 < plain[0] && plain[0] + 10 < light[0],
        "{dark:?} {plain:?} {light:?}"
    );
    for [r, g, b] in [dark, light] {
        assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1);
    }
    let other = shot(&[("monochrome", "true"), ("hsl.green.l", "-80")]);
    assert_eq!(other, plain, "green says nothing about blue");
}

fn pool<T: Send>(threads: usize, f: impl FnOnce() -> T + Send) -> T {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(f)
}

/// S02-A5: every golden (v1 and new) renders to the same bytes with 1 and with 8 rayon threads.
#[test]
fn s02_a5_goldens_equal_for_1_and_8_threads() {
    set_exact_math(true);
    let all = || {
        let mut v: Vec<(String, image::RgbImage)> = Vec::new();
        for id in presets::load_all().keys() {
            v.push((format!("preset-{id}"), render(id, &[])));
        }
        for (name, k, val) in SLIDERS {
            v.push((
                format!("slider-{name}"),
                render("true-natural", &[(k, val)]),
            ));
        }
        for (name, k, val) in SLIDERS {
            v.push((
                format!("float-slider-{name}"),
                render_f("true-natural", &[(k, val)]),
            ));
        }
        for (name, _, _) in NEW_GOLDENS {
            v.push(((*name).to_string(), new_golden(name)));
        }
        // Stage-5 parts that run rows in parallel: the resize and a lens resample (synthetic knots).
        let (p, frame) = developed("true-natural", &[("straighten", "5")]);
        let g = &p.geometry;
        let resized = rawflow_core::geometry::resize(frame.clone(), 100);
        v.push(("resize-100".to_string(), quantize8(&resized)));
        let knots = [1.0f32, 1.01, 1.03];
        let lens = rawflow_core::geometry::apply(frame, g, 1, Some(&knots));
        v.push(("lens-knots-straighten".to_string(), quantize8(&lens)));
        v
    };
    let (one, eight) = (pool(1, all), pool(8, all));
    for ((name, a), (_, b)) in one.iter().zip(&eight) {
        assert_eq!(a.as_raw(), b.as_raw(), "{name}");
    }
    assert_eq!(one.len(), eight.len());
}

/// S02-A6: at scale 0.5 a sharpen radius of 0.5 (σ 0.25) is skipped, 1.0 (σ 0.5) is not.
#[test]
fn s02_a6_small_sigma_is_skipped() {
    set_exact_math(true);
    let at = |amount: f32, radius: f32| {
        dev(
            &params(|p| {
                p.sharpen_amount = amount;
                p.sharpen_radius = radius;
            }),
            detail_chart(),
            0.5,
        )
    };
    let off = at(0.0, 1.0);
    assert!(
        at(100.0, 0.5).as_raw() == off.as_raw(),
        "σ 0.25 was not skipped"
    );
    assert!(
        at(100.0, 1.0).as_raw() != off.as_raw(),
        "σ 0.5 had no effect"
    );
}

/// S02-A26: `nr` leaves a uniform image alone, and keeps the mean of a noisy dark patch (the
/// unbiased inverse).
#[test]
fn s02_a26_nr_keeps_uniform_images_and_dark_means() {
    set_exact_math(true);
    let uniform = vec![[0.18f32; 3]; W * H];
    let nr = params(|p| {
        p.nr_luma = 100.0;
        p.nr_color = 100.0;
    });
    assert_eq!(
        dev(&nr, uniform.clone(), 1.0).as_raw(),
        dev(&rawflow_core::look::Params::default(), uniform, 1.0).as_raw()
    );
    let mut s: u32 = 9;
    let mut gauss = || {
        // Sum of 4 uniforms, centred: close enough to normal for a mean test.
        (0..4)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 8) as f32 / 16_777_216.0 - 0.5
            })
            .sum::<f32>()
    };
    let src: Vec<[f32; 3]> = (0..W * H)
        .map(|_| [0.02f32, 0.03, 0.025].map(|m| (m + 0.6 * m.sqrt() * 0.05 * gauss()).max(0.0)))
        .collect();
    let mean = |px: &[[f32; 3]], c: usize| {
        px.iter().map(|p| f64::from(p[c])).sum::<f64>() / px.len() as f64
    };
    let mut px = src.clone();
    rawflow_core::render::denoise(&mut px, W, H, &nr, 1.0);
    assert_ne!(px, src, "nr did nothing");
    for c in 0..3 {
        let (a, b) = (mean(&src, c), mean(&px, c));
        eprintln!(
            "channel {c}: mean {a:.6} → {b:.6} ({:+.2}%)",
            (b - a) / a * 100.0
        );
        assert!(((b - a) / a).abs() <= 0.01, "channel {c}: mean {a} → {b}");
    }
}

/// S02-A31: sharpen leaves a uniform image alone, and with masking 100 an image of Y span ≤ 0.04.
#[test]
fn s02_a31_sharpen_cases() {
    set_exact_math(true);
    let sharp = |masking: f32| {
        params(|p| {
            p.sharpen_amount = 100.0;
            p.sharpen_masking = masking;
        })
    };
    let none = rawflow_core::look::Params::default();
    let uniform = vec![[0.18f32; 3]; W * H];
    assert_eq!(
        dev(&sharp(0.0), uniform.clone(), 1.0).as_raw(),
        dev(&none, uniform, 1.0).as_raw()
    );
    let ramp: Vec<[f32; 3]> = (0..W * H)
        .map(|i| [0.17 + 0.02 * (i % W) as f32 / (W - 1) as f32; 3])
        .collect();
    let (masked, plain) = (
        dev(&sharp(100.0), ramp.clone(), 1.0),
        dev(&none, ramp.clone(), 1.0),
    );
    let span = srgb_encode(0.19) - srgb_encode(0.17);
    assert!(span <= 0.04, "{span}");
    assert!(
        masked.as_raw() == plain.as_raw(),
        "masking 100 changed a flat-ish image"
    );
}

/// S02-A44: grain cell sizes at scale.
#[test]
fn s02_a44_grain_cells_at_scale() {
    set_exact_math(true);
    let grain = |size: f32| {
        params(|p| {
            p.grain_amount = 40.0;
            p.grain_size = size;
        })
    };
    let one = dev(&grain(1.0), chart(), 1.0);
    assert!(dev(&grain(2.0), chart(), 0.25).as_raw() == one.as_raw());
    assert!(dev(&grain(0.5), chart(), 1.0).as_raw() != one.as_raw());
}

/// S02-A46: amounts are read clamped to 0..100.
#[test]
fn s02_a46_amounts_are_clamped() {
    set_exact_math(true);
    let with = |f: fn(&mut rawflow_core::look::Params, f32), v: f32| {
        dev(&params(|p| f(p, v)), detail_chart(), 1.0)
    };
    let cases: [(fn(&mut rawflow_core::look::Params, f32), f32, f32); 4] = [
        (|p, v| p.nr_luma = v, 150.0, 100.0),
        (|p, v| p.nr_color = v, 150.0, 100.0),
        (|p, v| p.sharpen_amount = v, 130.0, 100.0),
        (
            |p, v| {
                p.sharpen_amount = 80.0;
                p.sharpen_masking = v;
            },
            -20.0,
            0.0,
        ),
    ];
    for (i, (f, over, clamped)) in cases.into_iter().enumerate() {
        assert_eq!(
            with(f, over).as_raw(),
            with(f, clamped).as_raw(),
            "case {i}"
        );
    }
}
