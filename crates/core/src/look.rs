// SPDX-License-Identifier: GPL-3.0-or-later
//! Editor model (SPEC §3 "Editor scope") and preset JSON v1 (research/editing-presets.md §5, §8).
//!
//! A photo's edit is an ordered, versioned op list so advanced mode can append new op kinds
//! (masks, heal…) later without a migration: `{"v":1,"strength":0.8,"ops":[{"basic":{…}},{"geometry":{…}}]}`.
//! Preset `adjust` uses the same `Basic` fields. Photo tweaks add on top of `preset × strength`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::geometry;
use crate::render::WbPreset;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

macro_rules! opt_struct {
    ($(#[$m:meta])* $name:ident { $($f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $( #[serde(default, skip_serializing_if = "Option::is_none")] pub $f: Option<$t>, )* }
    };
}

opt_struct!(
    /// Every basic slider. Ranges: see `range_for`.
    Basic {
        exposure_ev: f64, temp: f64, tint: f64,
        contrast: f64, skew: f64, highlights: f64, shadows: f64, whites: f64, blacks: f64,
        saturation: f64, vibrance: f64,
        hsl: Hsl, split_tone: SplitTone,
        clarity: f64, fade: f64, vignette: f64, grain: Grain, monochrome: bool,
    }
);
opt_struct!(Hsl {
    red: HslAdj,
    orange: HslAdj,
    yellow: HslAdj,
    green: HslAdj,
    aqua: HslAdj,
    blue: HslAdj,
    purple: HslAdj,
    magenta: HslAdj
});
opt_struct!(HslAdj {
    h: f64,
    s: f64,
    l: f64
});
opt_struct!(SplitTone {
    shadow_hue: f64,
    shadow_sat: f64,
    highlight_hue: f64,
    highlight_sat: f64,
    balance: f64
});
opt_struct!(Grain {
    amount: f64,
    size: f64
});
opt_struct!(
    /// Applied last, on the finished image. `crop` = [x, y, w, h] as fractions of the rotated image.
    Geometry { rotate: u32, straighten: f64, crop: [f64; 4] }
);

pub const HUES: [&str; 8] = [
    "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)] // ponytail: a few ops per photo; size is irrelevant
pub enum Op {
    Basic(Basic),
    Geometry(Geometry),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditDoc {
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    /// Per-photo normalisation chosen by `look auto` (snow +1.5 EV, sunset keeps WB, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalize: Option<NormalizeEdit>,
    #[serde(default)]
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalizeEdit {
    /// Added to the preset's target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_target_ev: Option<f64>,
    /// Overrides the preset's `auto_wb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_wb: Option<AutoWb>,
    /// EV added to people found by the subject model (look auto measures it; 0/None = off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_lift: Option<f64>,
}

/// White-balance help on top of as-shot: off, assist (nudge when close), full.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoWb {
    Off,
    #[default]
    Assist,
    Full,
}

impl Default for EditDoc {
    fn default() -> Self {
        Self {
            v: 1,
            strength: None,
            normalize: None,
            ops: Vec::new(),
        }
    }
}

impl EditDoc {
    /// Parse a stored edit. P1 stored a flat slider object; read it as one `basic` op.
    pub fn from_json(s: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if v.get("v").is_some() {
            return serde_json::from_value(v).map_err(|e| e.to_string());
        }
        let basic: Basic = serde_json::from_value(v).map_err(|e| e.to_string())?;
        let mut d = Self::default();
        if basic != Basic::default() {
            d.ops.push(Op::Basic(basic));
        }
        Ok(d)
    }

    /// Canonical JSON (no empty ops, defaults omitted) so equal edits hash equally.
    pub fn to_json(&self) -> String {
        let mut d = self.clone();
        d.ops.retain(|o| match o {
            Op::Basic(b) => *b != Basic::default(),
            Op::Geometry(g) => *g != Geometry::default(),
        });
        if d.strength == Some(1.0) {
            d.strength = None;
        }
        if d.normalize == Some(NormalizeEdit::default()) {
            d.normalize = None;
        }
        // Cannot fail: string keys and finite numbers only.
        serde_json::to_string(&d).unwrap_or_default()
    }

    pub fn basic(&self) -> Basic {
        self.ops
            .iter()
            .find_map(|o| {
                if let Op::Basic(b) = o {
                    Some(b.clone())
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }
    pub fn geometry(&self) -> Geometry {
        self.ops
            .iter()
            .find_map(|o| {
                if let Op::Geometry(g) = o {
                    Some(g.clone())
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }

    fn put_basic(&mut self, b: Basic) {
        self.ops.retain(|o| !matches!(o, Op::Basic(_)));
        self.ops.insert(0, Op::Basic(b));
    }
    fn put_geometry(&mut self, g: Geometry) {
        self.ops.retain(|o| !matches!(o, Op::Geometry(_)));
        self.ops.push(Op::Geometry(g));
    }

    /// `edit set` one key. Keys: `strength`, `rotate`, `straighten`, `crop=x,y,w,h`, or any
    /// basic slider path such as `exposure_ev`, `hsl.orange.s`, `split_tone.shadow_hue`, `grain.amount`.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let num = || {
            value
                .parse::<f64>()
                .map_err(|_| format!("{key}: not a number: {value}"))
        };
        match key {
            "auto_wb" => {
                let m = match value {
                    "off" => AutoWb::Off,
                    "assist" => AutoWb::Assist,
                    "full" => AutoWb::Full,
                    _ => return Err(format!("auto_wb: use off, assist or full, not {value}")),
                };
                self.normalize.get_or_insert_with(Default::default).auto_wb = Some(m);
            }
            "subject_lift" => {
                let v = num()?;
                check(key, v, -1.0, 1.5)?;
                self.normalize
                    .get_or_insert_with(Default::default)
                    .subject_lift = Some(v);
            }
            "strength" => {
                let v = num()?;
                check(key, v, 0.0, 1.5)?;
                self.strength = Some(v);
            }
            "rotate" | "straighten" | "crop" => {
                let mut g = self.geometry();
                match key {
                    "rotate" => {
                        let v = num()?;
                        if ![0.0, 90.0, 180.0, 270.0].contains(&v) {
                            return Err("rotate must be 0, 90, 180 or 270".into());
                        }
                        g.rotate = Some(v as u32);
                    }
                    "straighten" => {
                        let v = num()?;
                        check(key, v, -45.0, 45.0)?;
                        g.straighten = Some(v);
                    }
                    _ => {
                        let p: Vec<f64> = value
                            .split(',')
                            .map(|x| x.trim().parse::<f64>())
                            .collect::<Result<_, _>>()
                            .map_err(|_| "crop=x,y,w,h (fractions 0..1)".to_string())?;
                        let c: [f64; 4] = p
                            .try_into()
                            .map_err(|_| "crop needs 4 numbers: x,y,w,h".to_string())?;
                        validate_crop(&c)?;
                        g.crop = Some(c);
                    }
                }
                self.put_geometry(g);
            }
            _ => {
                let mut v = serde_json::to_value(self.basic()).map_err(|e| e.to_string())?;
                let leaf = match value {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    _ => serde_json::Number::from_f64(num()?)
                        .map(Value::Number)
                        .ok_or("not finite")?,
                };
                set_path(&mut v, key, leaf);
                let b: Basic = serde_json::from_value(v)
                    .map_err(|e| format!("unknown or invalid key {key}: {e}"))?;
                validate_basic(&b)?;
                self.put_basic(b);
            }
        }
        Ok(())
    }
}

fn set_path(root: &mut Value, path: &str, leaf: Value) {
    let mut cur = root;
    let parts: Vec<&str> = path.split('.').collect();
    for (i, p) in parts.iter().enumerate() {
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let Some(obj) = cur.as_object_mut() else {
            return;
        };
        if i == parts.len() - 1 {
            obj.insert((*p).to_string(), leaf);
            return;
        }
        cur = obj.entry(*p).or_insert_with(|| Value::Object(Map::new()));
    }
}

fn check(key: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if (lo..=hi).contains(&v) {
        Ok(())
    } else {
        Err(format!("{key}={v} out of range {lo}..{hi}"))
    }
}

/// Allowed range for a basic slider, by its last path segment.
fn range_for(path: &str) -> (f64, f64) {
    match path.rsplit('.').next().unwrap_or(path) {
        "exposure_ev" => (-3.0, 3.0),
        "shadow_hue" | "highlight_hue" => (0.0, 360.0),
        "shadow_sat" | "highlight_sat" | "amount" | "fade" => (0.0, 100.0),
        "size" => (0.5, 4.0),
        _ => (-100.0, 100.0),
    }
}

/// Check every number in a `Basic` against its range.
pub fn validate_basic(b: &Basic) -> Result<(), String> {
    fn walk(v: &Value, path: &str, errs: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| {
                walk(
                    v,
                    &if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    },
                    errs,
                )
            }),
            Value::Number(n) => {
                let x = n.as_f64().unwrap_or(f64::NAN);
                let (lo, hi) = range_for(path);
                if let Err(e) = check(path, x, lo, hi) {
                    errs.push(e);
                }
            }
            _ => {}
        }
    }
    let mut errs = Vec::new();
    walk(
        &serde_json::to_value(b).map_err(|e| e.to_string())?,
        "",
        &mut errs,
    );
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("; "))
    }
}

pub fn validate_crop(c: &[f64; 4]) -> Result<(), String> {
    let [x, y, w, h] = *c;
    if c.iter().all(|v| (0.0..=1.0).contains(v))
        && w >= 0.05
        && h >= 0.05
        && x + w <= 1.0 + 1e-9
        && y + h <= 1.0 + 1e-9
    {
        Ok(())
    } else {
        Err(format!(
            "crop {c:?} must be fractions with x+w ≤ 1, y+h ≤ 1, w,h ≥ 0.05"
        ))
    }
}

// ---------- preset JSON v1 ----------

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub normalize: Normalize,
    #[serde(default)]
    pub adjust: Basic,
    #[serde(default)]
    pub lut: Option<LutRef>,
    pub attribution: Attribution,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Normalize {
    #[serde(default)]
    pub exposure_target_ev: f64,
    #[serde(default)]
    pub auto_wb: AutoWb,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LutRef {
    /// Path relative to the preset file.
    pub file: String,
    pub input_space: String,
    pub strength: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Attribution {
    pub authors: Vec<Author>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub license_url: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_commit: Option<String>,
    #[serde(default)]
    pub retrieved: Option<String>,
    #[serde(default)]
    pub derived_from: Vec<Value>,
    #[serde(default)]
    pub copyright: Option<String>,
    #[serde(default)]
    pub trademark_note: Option<String>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub verified_by: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
    /// website / x / instagram / github …; null when unverified.
    #[serde(default)]
    pub links: Option<std::collections::BTreeMap<String, Option<String>>>,
}

impl Preset {
    /// Key stored per photo and hashed into the edit hash.
    pub fn key(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

// ---------- resolved parameters the pipeline reads ----------

/// Per-channel curve points `[x, y]` (S02 §3.7). An empty list is the identity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Curves {
    pub luma: Vec<[f32; 2]>,
    pub r: Vec<[f32; 2]>,
    pub g: Vec<[f32; 2]>,
    pub b: Vec<[f32; 2]>,
}

/// Plain f32 parameters after combining `preset × strength + photo tweaks`.
#[derive(Debug, Clone)]
pub struct Params {
    pub exposure_target_ev: f32,
    pub auto_wb: AutoWb,
    pub exposure_ev: f32,
    pub temp: f32,
    pub tint: f32,
    pub contrast: f32,
    pub skew: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub saturation: f32,
    pub vibrance: f32,
    /// [hue][h, s, l] in HUES order.
    pub hsl: [[f32; 3]; 8],
    /// shadow_hue, shadow_sat, midtone_hue, midtone_sat, highlight_hue, highlight_sat, balance: `edit::SPLIT_FIELDS`
    pub split: [f32; 7],
    pub clarity: f32,
    /// Edge-aware clarity (guided-filter base layer instead of box blur); defaults off to keep goldens identical.
    pub clarity_edge_aware: bool,
    pub fade: f32,
    pub vignette: f32,
    pub grain_amount: f32,
    pub grain_size: f32,
    /// 0 = colour, 1 = full monochrome; a preset's mono fades in with strength.
    pub mono: f32,
    pub lut_strength: f32,
    pub geometry: geometry::Geometry,
    /// Per-channel auto-WB gains measured on the photo (None = as shot). Set by `render`.
    pub wb_auto: Option<[f32; 3]>,
    /// EV added inside the person mask (0 = off).
    pub subject_lift: f32,
    /// `detail.nr` luma and colour amounts and the luma detail kept (S02 §3.4); read clamped to 0..100.
    pub nr_luma: f32,
    pub nr_color: f32,
    pub nr_detail: f32,
    /// Noise σ of the photo's Y, C1, C2 planes (`render::nr_sigma` on the full decode; None =
    /// measure on the pixels given). Set by `render` and the preview, like `wb_auto`.
    pub nr_sigma: Option<[f32; 3]>,
    /// `detail.dehaze` (S02 §3.4a), read clamped to 0..100.
    pub dehaze: f32,
    /// The photo's haze map (`render::haze_map` on the full decode; None = measure on the pixels
    /// given). Set by `render` and the preview, like `nr_sigma`.
    pub haze: Option<std::sync::Arc<crate::render::HazeMap>>,
    /// `detail.sharpen` (S02 §3.8): amount and masking read clamped to 0..100; radius 1.0 when unset.
    pub sharpen_amount: f32,
    pub sharpen_radius: f32,
    pub sharpen_masking: f32,
    /// Picker gains `[r, b]` relative to green (S01 §3.2); `[1, 1]` = none.
    pub wb_pick: [f32; 2],
    /// Curves of the preset (already blended by strength) and of the photo (S02 §3.7).
    pub curves_preset: Curves,
    pub curves_photo: Curves,
    /// `optics.distortion` (S01 §3.2): lens correction on or off.
    pub distortion: bool,
    /// `optics.distortion_amount` (S01 §3.2), −100..100 on top of it; 0 = none (`lens::in_use`).
    pub distortion_amount: f32,
    /// Applied through `wb_cam` (S02 §3.5).
    pub wb_preset: WbPreset,
    /// `wb_preset` for this photo's camera (None = as shot, or ignored). Set by `render` and the preview, like `wb_auto`.
    pub wb_cam: Option<crate::render::CamWb>,
    /// The photo's retouch spots (`retouch::apply`, before every other stage); empty = no pass.
    pub retouch: Vec<crate::edit::Spot>,
    /// The photo's masks (S01 §3.2.1).
    pub local: Vec<crate::edit::LocalMask>,
    /// `local` ready to draw (`local::layers`). Set by `render`, like `wb_auto`; empty = no mask is drawn.
    pub local_layers: Vec<crate::local::Layer>,
}

impl Default for Params {
    /// Every field neutral.
    fn default() -> Self {
        Self {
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
            geometry: geometry::Geometry::default(),
            wb_auto: None,
            subject_lift: 0.0,
            nr_luma: 0.0,
            nr_color: 0.0,
            nr_detail: 50.0,
            nr_sigma: None,
            dehaze: 0.0,
            haze: None,
            sharpen_amount: 0.0,
            sharpen_radius: 1.0,
            sharpen_masking: 0.0,
            wb_pick: [1.0, 1.0],
            curves_preset: Curves::default(),
            curves_photo: Curves::default(),
            distortion: true,
            distortion_amount: 0.0,
            wb_preset: WbPreset::default(),
            wb_cam: None,
            retouch: Vec::new(),
            local: Vec::new(),
            local_layers: Vec::new(),
        }
    }
}

impl From<&geometry::Geometry> for Geometry {
    /// The v1 8-bit stage-5 path (`render::apply_geometry`) from resolved geometry; flips are not v1.
    fn from(g: &geometry::Geometry) -> Self {
        Self {
            rotate: (g.rotate != 0).then_some(g.rotate),
            straighten: (g.straighten != 0.0).then_some(g.straighten),
            crop: (g.crop != [0.0, 0.0, 1.0, 1.0]).then_some(g.crop),
        }
    }
}

fn flat(b: &Basic) -> Params {
    let f = |x: Option<f64>| x.unwrap_or(0.0) as f32;
    let mut p = Params {
        exposure_ev: f(b.exposure_ev),
        temp: f(b.temp),
        tint: f(b.tint),
        contrast: f(b.contrast),
        skew: f(b.skew),
        highlights: f(b.highlights),
        shadows: f(b.shadows),
        whites: f(b.whites),
        blacks: f(b.blacks),
        saturation: f(b.saturation),
        vibrance: f(b.vibrance),
        clarity: f(b.clarity),
        fade: f(b.fade),
        vignette: f(b.vignette),
        mono: if b.monochrome.unwrap_or(false) {
            1.0
        } else {
            0.0
        },
        ..Default::default()
    };
    if let Some(h) = &b.hsl {
        let all = [
            &h.red, &h.orange, &h.yellow, &h.green, &h.aqua, &h.blue, &h.purple, &h.magenta,
        ];
        for (out, a) in p.hsl.iter_mut().zip(all) {
            if let Some(a) = a {
                *out = [f(a.h), f(a.s), f(a.l)];
            }
        }
    }
    if let Some(s) = &b.split_tone {
        p.split = [
            f(s.shadow_hue),
            f(s.shadow_sat),
            0.0,
            0.0,
            f(s.highlight_hue),
            f(s.highlight_sat),
            f(s.balance),
        ];
    }
    if let Some(g) = &b.grain {
        p.grain_amount = f(g.amount);
        p.grain_size = f(g.size);
    }
    p
}

/// `preset.adjust × strength + photo basic`. Hues and grain size are not scaled.
pub fn resolve(preset: &Preset, edit: &EditDoc) -> Params {
    let s = edit.strength.unwrap_or(1.0) as f32;
    let a = flat(&preset.adjust);
    let b = flat(&edit.basic());
    let mut p = Params {
        exposure_target_ev: (preset.normalize.exposure_target_ev * s as f64
            + edit
                .normalize
                .as_ref()
                .and_then(|n| n.exposure_target_ev)
                .unwrap_or(0.0)) as f32,
        auto_wb: edit
            .normalize
            .as_ref()
            .and_then(|n| n.auto_wb)
            .unwrap_or(preset.normalize.auto_wb),
        subject_lift: edit
            .normalize
            .as_ref()
            .and_then(|n| n.subject_lift)
            .unwrap_or(0.0) as f32,
        exposure_ev: a.exposure_ev * s + b.exposure_ev,
        temp: a.temp * s + b.temp,
        tint: a.tint * s + b.tint,
        contrast: a.contrast * s + b.contrast,
        skew: a.skew * s + b.skew,
        highlights: a.highlights * s + b.highlights,
        shadows: a.shadows * s + b.shadows,
        whites: a.whites * s + b.whites,
        blacks: a.blacks * s + b.blacks,
        saturation: a.saturation * s + b.saturation,
        vibrance: a.vibrance * s + b.vibrance,
        clarity: a.clarity * s + b.clarity,
        fade: a.fade * s + b.fade,
        vignette: a.vignette * s + b.vignette,
        grain_amount: a.grain_amount * s + b.grain_amount,
        grain_size: if b.grain_size > 0.0 {
            b.grain_size
        } else {
            a.grain_size
        },
        mono: b.mono.max(a.mono * s.clamp(0.0, 1.0)),
        lut_strength: preset.lut.as_ref().map_or(0.0, |l| l.strength as f32) * s,
        geometry: {
            let g = edit.geometry();
            geometry::Geometry {
                rotate: g.rotate.unwrap_or(0),
                straighten: g.straighten.unwrap_or(0.0),
                crop: g.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]),
                ..Default::default()
            }
        },
        ..Default::default()
    };
    for ((out, x), y) in p.hsl.iter_mut().zip(&a.hsl).zip(&b.hsl) {
        *out = [x[0] * s + y[0], x[1] * s + y[1], x[2] * s + y[2]];
    }
    // Split tone: the photo's hue wins if it set one; saturations add.
    let pick = |pa: f32, pb: f32, sb: f32| if sb != 0.0 { pb } else { pa };
    p.split = [
        pick(a.split[0], b.split[0], b.split[1]),
        a.split[1] * s + b.split[1],
        pick(a.split[2], b.split[2], b.split[3]),
        a.split[3] * s + b.split[3],
        pick(a.split[4], b.split[4], b.split[5]),
        a.split[5] * s + b.split[5],
        a.split[6] * s + b.split[6],
    ];
    p
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn set_keys_validate_and_canonicalize() {
        let mut d = EditDoc::default();
        d.set("exposure_ev", "0.30").unwrap();
        d.set("hsl.orange.s", "10").unwrap();
        d.set("split_tone.shadow_hue", "200").unwrap();
        d.set("grain.amount", "20").unwrap();
        d.set("monochrome", "true").unwrap();
        d.set("crop", "0.1,0.1,0.8,0.8").unwrap();
        d.set("rotate", "90").unwrap();
        d.set("strength", "0.7").unwrap();
        let back = EditDoc::from_json(&d.to_json()).unwrap();
        assert_eq!(back.to_json(), d.to_json());
        assert_eq!(back.basic().hsl.unwrap().orange.unwrap().s, Some(10.0));

        assert!(d.set("hsl.orange.s", "101").is_err());
        assert!(d.set("vibrancy", "1").is_err(), "typo must be rejected");
        assert!(d.set("hsl.teal.s", "1").is_err());
        assert!(d.set("rotate", "45").is_err());
        assert!(d.set("crop", "0.5,0,0.6,1").is_err());
        assert!(d.set("strength", "2").is_err());
        assert_eq!(EditDoc::default().to_json(), r#"{"v":1,"ops":[]}"#);
    }

    #[test]
    fn reads_p1_flat_edits() {
        let d = EditDoc::from_json(r#"{"exposure_ev":0.3}"#).unwrap();
        assert_eq!(d.basic().exposure_ev, Some(0.3));
        assert_eq!(EditDoc::from_json("{}").unwrap(), EditDoc::default());
    }

    #[test]
    fn strength_scales_preset_not_photo_tweaks() {
        let p: Preset = serde_json::from_str(
            r#"{"schema":1,"id":"t","name":"T","version":"1","adjust":{"contrast":40},
                "attribution":{"authors":[{"name":"x"}],"license":"CC0-1.0","verified":true}}"#,
        )
        .unwrap();
        let mut e = EditDoc::default();
        e.set("strength", "0.5").unwrap();
        e.set("contrast", "10").unwrap();
        assert_eq!(resolve(&p, &e).contrast, 30.0);
    }
}
