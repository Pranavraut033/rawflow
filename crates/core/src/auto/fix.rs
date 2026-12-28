// SPDX-License-Identifier: GPL-3.0-or-later
//! Auto that corrects the photo (S15 §3.4): one button for everything, for Fine-tune or for one section. Each part is
//! measured on this photo and written as ordinary values; it never picks a look.
//!
//! The parts run in a fixed order, light last: it is measured on the picture the other parts make, so a second press
//! measures the same picture and writes the same bytes. Lens is no part: a camera's own correction is on by itself.
//! Straighten joins `AutoPartId` and `AutoScope::All` when it is built.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{light, noise, own_delta, with_light, with_noise, without_light_ops, without_nr_ops};
use crate::edit::{self, fine_tune, AutoWb, EditDoc, EditError};
use crate::library::{BatchItem, Hash, Library, Origin, StateDoc};
use crate::preview::{Engine, PreviewError, SessionId};
use crate::render::RenderError;
use crate::workflow::current_doc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

/// Which Auto button was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AutoScope {
    All,
    FineTune,
    Light,
    Wb,
    Detail,
}

impl AutoScope {
    /// A scope as the CLI takes it; anything else is `E_ARG`.
    pub fn parse(name: &str) -> Result<Self, EditError> {
        serde_json::from_value(json!(name)).map_err(|_| EditError::Arg {
            name: "scope".to_string(),
            why: "use all, fine_tune, light, wb or detail".to_string(),
        })
    }

    fn has(self, part: AutoPartId) -> bool {
        match self {
            Self::All | Self::FineTune => true,
            Self::Light => part == AutoPartId::Light,
            Self::Wb => part == AutoPartId::Wb,
            Self::Detail => part == AutoPartId::Noise,
        }
    }
}

/// One thing Auto corrects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AutoPartId {
    Light,
    Wb,
    Noise,
}

impl AutoPartId {
    /// In the order of the panel's sections.
    const ALL: [AutoPartId; 3] = [Self::Light, Self::Wb, Self::Noise];

    pub fn parse(name: &str) -> Result<Self, EditError> {
        serde_json::from_value(json!(name)).map_err(|_| EditError::Arg {
            name: "part".to_string(),
            why: "use light, wb or noise".to_string(),
        })
    }

    /// The panel section the part belongs to.
    fn section(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Wb => "wb",
            Self::Noise => "detail",
        }
    }

    /// The panel fields the part writes.
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Light => &[
                "basic.exposure_ev",
                "basic.highlights",
                "basic.shadows",
                "basic.whites",
                "basic.blacks",
            ],
            Self::Wb => &[
                "basic.wb_preset",
                "basic.wb_pick",
                "basic.temp",
                "basic.tint",
            ],
            Self::Noise => &["detail.nr.luma", "detail.nr.color", "detail.nr.detail"],
        }
    }

    /// `to` with everything of this part as `from` has it.
    fn copy(self, to: &EditDoc, from: &EditDoc) -> Result<EditDoc, EditError> {
        let out = to.with_fields_of(from, self.fields())?;
        if self == Self::Wb {
            return out.with_fields_of(from, &["normalize.auto_wb"]);
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AutoState {
    /// The part's values are different now; it can be taken back.
    Changed,
    /// The values were already what Auto measures.
    Nothing,
    /// The photo gives nothing to measure by; left alone.
    Unsure,
}

/// One row of the list shown after Auto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AutoPart {
    pub id: AutoPartId,
    /// The panel section (`PanelSection.id`).
    pub section: String,
    pub state: AutoState,
    /// "Light +0.4", "White balance cooler", "Noise 18", "Noise: nothing to do".
    pub words: String,
}

/// What Auto did to one photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AutoFix {
    /// The photo's edit now.
    pub doc: EditDoc,
    /// False: nothing changed and no history step was written.
    pub wrote: bool,
    pub parts: Vec<AutoPart>,
}

/// A value set by hand that Auto would replace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HandValue {
    /// The panel section whose Auto button replaces it (`PanelSection.id`).
    pub section: String,
    /// The field, an S01 path.
    pub path: String,
    /// The control's name on the panel ("Exposure").
    pub label: String,
}

/// The badge of the Auto buttons.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AutoReplaces {
    /// How many of the photos have at least one such value.
    pub photos: u32,
    /// Every such value once, in the panel's order.
    pub values: Vec<HandValue>,
}

/// White balance from the measured correction `gains`: `basic.temp` and `basic.tint` on top of the look's own, so its
/// warmth stays. Half the correction in log terms, as `auto_wb: assist` takes, so warm light stays a little warm.
fn with_wb(cur: &EditDoc, gains: [f32; 3]) -> Result<EditDoc, EditError> {
    let [r, g, b] = gains.map(f64::from);
    // `render::wb_gains` the other way round.
    let temp = 0.5 * 100.0 * (r / b).log2() / 0.7;
    let tint = 0.5 * -100.0 * (g / (r * b).sqrt()).log2() / 0.25;
    let mut base = cur.with_fields_of(&EditDoc::default(), AutoPartId::Wb.fields())?;
    // The estimate is never exactly neutral: a correction nobody would see is none.
    let slight = temp.abs() < 3.0 && tint.abs() < 3.0;
    if slight {
        return Ok(base.canonical());
    }
    let ft = fine_tune(&base)?;
    for (path, v) in [("basic.temp", temp), ("basic.tint", tint)] {
        base.set_value(path, json!(own_delta(&ft, path, v, 1.0)))?;
    }
    // The renderer's own correction would come on top of the values just written.
    if ft.auto_wb != AutoWb::Off {
        base.set_value("normalize.auto_wb", json!("off"))?;
    }
    Ok(base.canonical())
}

/// All but 0.5 % of the picture is black or all but 0.5 % is white, as with the lens cap on: no light to judge.
fn blank(luma: &[u32]) -> bool {
    let sum = |bins: &[u32]| bins.iter().map(|&n| u64::from(n)).sum::<u64>();
    let total = sum(luma);
    let lit = sum(luma.get(8..).unwrap_or_default());
    let dark = sum(luma.get(..254).unwrap_or_default());
    lit * 200 < total || dark * 200 < total
}

fn num(doc: &EditDoc, path: &str) -> f64 {
    doc.get_value(path)
        .and_then(|v| v.as_f64())
        .unwrap_or_default()
}

fn wb_words(doc: &EditDoc) -> String {
    let (temp, tint) = (num(doc, "basic.temp"), num(doc, "basic.tint"));
    let how = if temp == 0.0 && tint == 0.0 {
        "as shot"
    } else if temp.abs() >= tint.abs() {
        if temp > 0.0 {
            "warmer"
        } else {
            "cooler"
        }
    } else if tint > 0.0 {
        "less green"
    } else {
        "less magenta"
    };
    format!("White balance {how}")
}

fn light_words(doc: &EditDoc) -> String {
    let ev = num(doc, "basic.exposure_ev");
    if ev == 0.0 {
        return "Light evened out".to_string();
    }
    let text = format!("{ev:+.2}");
    format!("Light {}", text.trim_end_matches('0').trim_end_matches('.'))
}

/// `doc` after Auto for `scope`, measured on `session`'s photo, and what each part did. Writes nothing.
pub fn fix_doc(
    engine: &Engine,
    session: SessionId,
    doc: &EditDoc,
    scope: AutoScope,
) -> Result<(EditDoc, Vec<AutoPart>), PreviewError> {
    let mut cur = doc.canonical();
    let mut parts = Vec::new();
    for id in [AutoPartId::Wb, AutoPartId::Noise, AutoPartId::Light] {
        if !scope.has(id) {
            continue;
        }
        let (name, found) = match id {
            AutoPartId::Wb => {
                let next = engine
                    .wb_full(session)?
                    .map(|g| with_wb(&cur, g))
                    .transpose()?;
                ("White balance", next.map(|d| (wb_words(&d), d)))
            }
            AutoPartId::Noise => {
                let n = noise(engine.nr_sigma(session)?);
                let base = without_nr_ops(&cur);
                let mut next = with_noise(&base, n)?;
                // Written only where it says something: the default is 50 already.
                let detail = "detail.nr.detail";
                let ft = fine_tune(&base)?;
                let same = ft
                    .fields
                    .iter()
                    .any(|f| f.path == detail && f.shown == n.detail);
                if same && cur.get_value(detail) != next.get_value(detail) {
                    next = next.with_fields_of(&base, &[detail])?;
                }
                let words = if n.luma == 0.0 && n.color > 0.0 {
                    format!("Colour noise {}", n.color)
                } else {
                    format!("Noise {}", n.luma)
                };
                ("Noise", Some((words, next)))
            }
            AutoPartId::Light => {
                let base = without_light_ops(&cur);
                let hist = engine.histogram_ref(session, &base)?;
                let next = (!blank(&hist.luma))
                    .then(|| with_light(&base, light(&hist)))
                    .transpose()?;
                ("Light", next.map(|d| (light_words(&d), d)))
            }
        };
        let (state, words) = match found {
            None => (AutoState::Unsure, format!("{name}: not sure, left alone")),
            Some((_, next)) if next == cur => {
                (AutoState::Nothing, format!("{name}: nothing to do"))
            }
            Some((words, next)) => {
                cur = next;
                (AutoState::Changed, words)
            }
        };
        parts.push(AutoPart {
            id,
            section: id.section().to_string(),
            state,
            words,
        });
    }
    parts.sort_by_key(|p| AutoPartId::ALL.iter().position(|id| *id == p.id));
    Ok((cur, parts))
}

/// `fix_doc` for a photo of the library as it is now, with the cursor it was read at.
fn measured(
    lib: &Library,
    engine: &Engine,
    hash: &str,
    scope: AutoScope,
) -> Result<(EditDoc, BatchItem, Vec<AutoPart>), PreviewError> {
    let (st, cursor) = lib.state_and_cursor(hash)?;
    let cur = match &st.document {
        StateDoc::Current(d) => d.clone(),
        StateDoc::Newer { v, .. } => return Err(EditError::DocNewer { v: *v }.into()),
        StateDoc::Unreadable { .. } => return Err(EditError::DocParse.into()),
    };
    let file = st
        .original()
        .ok_or_else(|| RenderError::Io("the original is not on disk".to_string()))?;
    let (doc, parts) = engine.on_path(file, |id| fix_doc(engine, id, &cur, scope))?;
    let item = BatchItem {
        hash: hash.to_string(),
        doc,
        reason: None,
        expect_cursor: Some(cursor.unwrap_or(0)),
    };
    Ok((cur, item, parts))
}

/// What Auto would commit for one photo of a batch (`workflow::auto_fix_batch`).
pub(crate) fn fix_item(
    lib: &Library,
    engine: &Engine,
    hash: &str,
    scope: AutoScope,
) -> Result<BatchItem, PreviewError> {
    measured(lib, engine, hash, scope).map(|(_, item, _)| item)
}

/// Auto on one photo: one history step with origin `auto`, or none when nothing changes. An edit that lands while the
/// photo is measured is never overwritten: it is measured again.
pub fn fix(
    lib: &Library,
    engine: &Engine,
    hash: &str,
    scope: AutoScope,
) -> Result<AutoFix, PreviewError> {
    for _ in 0..3 {
        let (_, item, parts) = measured(lib, engine, hash, scope)?;
        let rep = lib.commit_batch(std::slice::from_ref(&item), Origin::Auto)?;
        if rep.skipped.is_empty() {
            return Ok(AutoFix {
                doc: item.doc,
                wrote: !rep.changed.is_empty(),
                parts,
            });
        }
    }
    Err(EditError::LibraryBusy.into())
}

/// Takes one part of the last Auto back: its fields get the values they had before that Auto, one set by hand included;
/// everything else stays. One history step (origin `restore`); false when nothing had to change. `E_ARG` when no Auto
/// of the open version, up to where undo stands, changed the part.
pub fn take_back(
    lib: &Library,
    hash: &str,
    part: AutoPartId,
) -> Result<(EditDoc, bool), EditError> {
    let steps = lib.open_steps(hash)?;
    let before = steps.windows(2).find_map(|w| match w {
        [(origin, now), (_, was)] if origin == "auto" => match (now, was) {
            // "Suggest a look" has the same origin: a step that changed the look is not this Auto.
            (StateDoc::Current(now), StateDoc::Current(was))
                if (&now.preset, now.strength) == (&was.preset, was.strength) =>
            {
                let back = part.copy(now, was).ok()?;
                (back != now.canonical()).then_some(was)
            }
            _ => None,
        },
        _ => None,
    });
    let before = before.ok_or_else(|| EditError::Arg {
        name: "part".to_string(),
        why: "Auto did not change this part of the photo".to_string(),
    })?;
    let doc = part.copy(&current_doc(lib, hash)?, before)?;
    let wrote = lib.commit(hash, &doc, Origin::Restore, None)?;
    Ok((doc, wrote))
}

/// The values set by hand (`Library::hand_set`) that Auto for `scope` would replace in the photos `hashes`. One photo that is open
/// is measured, so a value Auto would leave as it is does not count.
// shortcut: other photos are not measured (each would need a decode), so a value equal to what Auto would write counts
// too; measure in a job if that over-count ever shows.
pub fn auto_replaces(
    lib: &Library,
    engine: &Engine,
    hashes: &[Hash],
    scope: AutoScope,
) -> Result<AutoReplaces, PreviewError> {
    let fields: Vec<&str> = AutoPartId::ALL
        .iter()
        .filter(|p| scope.has(**p))
        .flat_map(|p| p.fields())
        .copied()
        .collect();
    let (mut photos, mut found) = (0, BTreeSet::new());
    for hash in hashes {
        let mut own = lib.hand_set(hash, &fields)?;
        let open = || -> Result<bool, PreviewError> {
            let state = lib.state(hash)?;
            Ok(state
                .original()
                .is_some_and(|f| engine.session_for_path(f).is_some()))
        };
        if hashes.len() == 1 && !own.is_empty() && open()? {
            let (cur, item, _) = measured(lib, engine, hash, scope)?;
            let cur = cur.canonical();
            own.retain(|p| cur.get_value(p) != item.doc.get_value(p));
        }
        photos += u32::from(!own.is_empty());
        found.extend(own);
    }
    let panel = edit::panel();
    let values = AutoPartId::ALL
        .iter()
        .flat_map(|part| part.fields().iter().map(|path| (part.section(), *path)))
        .filter(|(_, path)| found.contains(path))
        .filter_map(|(section, path)| {
            let control = panel
                .sections
                .iter()
                .flat_map(|s| &s.controls)
                .find(|c| c.fields.iter().any(|f| f == path))?;
            Some(HandValue {
                section: section.to_string(),
                path: path.to_string(),
                label: control.label.clone(),
            })
        })
        .collect();
    Ok(AutoReplaces { photos, values })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// A textured picture of brightness `v` under light of the colour `cast`, with `grit` of noise.
    fn picture(v: f32, cast: [f32; 3], grit: f32) -> crate::render::Linear {
        let (w, h) = (96usize, 96usize);
        let mut seed = 7u32;
        let px = (0..w * h)
            .map(|i| {
                let t = v * (1.0 + 0.6 * ((i % w) as f32 / 9.0).sin());
                cast.map(|c| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let u = (seed >> 8) as f32 / 16_777_216.0 - 0.5;
                    (t * c + u * grit).clamp(0.0, 1.0)
                })
            })
            .collect();
        crate::render::Linear {
            px,
            w,
            h,
            orientation: 1,
            raw: false,
            knots: None,
            cam: None,
        }
    }

    fn env() -> std::sync::MutexGuard<'static, ()> {
        crate::presets::PRESETS_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    const ODD: [f32; 3] = [1.15, 1.0, 0.85];

    #[test]
    fn s15_e4_auto_twice_equals_once_and_parts_come_back_alone() {
        let _env = env();
        let e = Engine::new(false);
        let s = e.open_linear(picture(0.05, ODD, 0.05)).unwrap();
        let mut doc = edit::implicit();
        for (k, v) in [
            ("contrast", "12"),
            ("temp", "40"),
            ("basic.wb_preset", "cloudy"),
        ] {
            doc.set(k, v).unwrap();
        }
        doc.set("normalize.auto_wb", "full").unwrap();
        use AutoScope::{All, Detail, FineTune, Light, Wb};
        for scope in [All, FineTune, Light, Wb, Detail] {
            let (once, parts) = fix_doc(&e, s, &doc, scope).unwrap();
            assert!(
                parts.iter().all(|p| p.state == AutoState::Changed),
                "{parts:?}"
            );
            let (twice, parts) = fix_doc(&e, s, &once, scope).unwrap();
            assert_eq!(
                once.to_canonical_json(),
                twice.to_canonical_json(),
                "{scope:?}"
            );
            assert!(
                parts.iter().all(|p| p.state == AutoState::Nothing),
                "{parts:?}"
            );
            assert_eq!(once.get_value("basic.contrast"), Some(json!(12.0)));
            assert_eq!(once.preset, doc.preset);
        }
        let (once, _) = fix_doc(&e, s, &doc, All).unwrap();
        let back = AutoPartId::Wb.copy(&once, &doc).unwrap();
        assert_eq!(num(&back, "basic.temp"), 40.0);
        assert_eq!(back.get_value("basic.wb_preset"), Some(json!("cloudy")));
        assert_eq!(back.get_value("normalize.auto_wb"), Some(json!("full")));
        for id in [AutoPartId::Light, AutoPartId::Noise] {
            assert!(id
                .fields()
                .iter()
                .all(|p| back.get_value(p) == once.get_value(p)));
        }
    }

    #[test]
    fn s15_e13_auto_follows_the_photo() {
        let _env = env();
        let e = Engine::new(false);
        let of = |v: f32, cast: [f32; 3]| {
            let s = e.open_linear(picture(v, cast, 0.0)).unwrap();
            let (d, parts) = fix_doc(&e, s, &edit::implicit(), AutoScope::All).unwrap();
            e.close(s);
            (d, parts)
        };
        let ev = |d: &EditDoc| num(d, "basic.exposure_ev");
        let ((dark, _), (bright, _), (warm, w)) = (
            of(0.03, [1.0; 3]),
            of(0.55, [1.0; 3]),
            of(0.17, [1.2, 1.0, 0.7]),
        );
        assert!(ev(&dark) > 0.3 && ev(&bright) < -0.1, "{dark:?} {bright:?}");
        assert_eq!(num(&dark, "basic.temp"), 0.0);
        assert!(num(&warm, "basic.temp") < -10.0, "{warm:?}");
        assert_eq!(w[1].words, "White balance cooler");
        let (good, parts) = of(0.17, [1.0; 3]);
        assert!(ev(&good).abs() <= 0.25, "{good:?}");
        assert_eq!(parts[2].words, "Noise: nothing to do");
        // One coloured lamp in the dark says nothing about the light, and a black frame has none.
        let black = |lamp: bool| {
            let mut lin = picture(0.2, [1.0; 3], 0.0);
            let w = lin.w;
            for (i, p) in lin.px.iter_mut().enumerate() {
                let on = lamp && i % w < 6 && i / w < 6;
                *p = if on {
                    [0.6, 0.3, 0.1 + (i % 3) as f32 * 0.1]
                } else {
                    [0.0; 3]
                };
            }
            let s = e.open_linear(lin).unwrap();
            let doc = edit::implicit();
            let (d, parts) = fix_doc(&e, s, &doc, AutoScope::All).unwrap();
            assert_eq!(d.canonical(), doc.canonical());
            [parts[1].state, parts[0].state]
        };
        assert_eq!(black(true), [AutoState::Unsure; 2]);
        assert_eq!(black(false), [AutoState::Unsure; 2]);
        // A flat picture has no edges to judge the light by.
        let mut flat = picture(0.2, [1.0; 3], 0.0);
        flat.px.fill([0.2; 3]);
        let s = e.open_linear(flat).unwrap();
        let (_, parts) = fix_doc(&e, s, &edit::implicit(), AutoScope::Wb).unwrap();
        assert_eq!(parts[0].state, AutoState::Unsure);
    }

    /// Noise in red and blue, as every camera's own white balance leaves it, is no colour of the light.
    #[test]
    fn s15_auto_wb_is_not_fooled_by_noise() {
        let _env = env();
        let e = Engine::new(false);
        let (w, h) = (2048usize, 1024usize);
        let mut lin = picture(0.2, [1.0; 3], 0.0);
        let mut seed = 7u32;
        lin.px = (0..w * h)
            .map(|i| {
                let t = 0.2 * (1.0 + 0.6 * ((i % w) as f32 / 9.0).sin());
                [0.08, 0.02, 0.08].map(|grit| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    t + ((seed >> 8) as f32 / 16_777_216.0 - 0.5) * grit
                })
            })
            .collect();
        (lin.w, lin.h) = (w, h);
        let s = e.open_linear(lin).unwrap();
        let (d, _) = fix_doc(&e, s, &edit::implicit(), AutoScope::Wb).unwrap();
        // Measured on the full decode it runs into the slider's end.
        assert!(num(&d, "basic.tint").abs() < 10.0, "{d:?}");
    }

    /// The written values make half the measured correction, whatever `render::wb_gains` looks like.
    #[test]
    fn s15_auto_wb_values_undo_the_gains() {
        let _env = env();
        let full = crate::render::wb_gains(-60.0, 24.0);
        let d = with_wb(&edit::implicit(), full).unwrap();
        assert_eq!(
            (num(&d, "basic.temp"), num(&d, "basic.tint")),
            (-30.0, 12.0)
        );
        // A correction nobody would see only clears the hand values.
        let mut own = edit::implicit();
        own.set("temp", "5").unwrap();
        let near = crate::render::wb_gains(-2.0, 1.0);
        let plain = with_wb(&edit::implicit(), near).unwrap();
        assert_eq!(with_wb(&own, near).unwrap(), plain);
        // The default look corrects by itself (`assist`): that goes off, or it would count twice.
        assert_eq!(d.get_value("normalize.auto_wb"), Some(json!("off")));
    }
}
