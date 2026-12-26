// SPDX-License-Identifier: GPL-3.0-or-later
//! The adaptive edit panel (S10 §2.4): which controls show before "More", pin and unpin, promotion
//! of often-used controls, and one app run's state. Ids this version does not know are kept.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{FolderId, Library, PanelLayout, Setting};
use crate::edit::{
    implicit, panel, ControlKind, EditDoc, EditError, Loaded, PanelControl, PanelSection,
};
use crate::export::ExportError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Promotion: a count of at least this, at most this many controls per run.
pub const PROMOTE_AT: u64 = 3;
pub const PROMOTE_MAX: usize = 2;
/// Suggested controls at the top of Fine-tune: top 4, falling back to device-wide usage below 5 edited photos.
pub const SUGGESTED_MAX: usize = 4;
pub const SUGGESTED_MIN_EDITED: usize = 5;

/// Per-control use counts, one per device (local key `control_usage`).
pub type UsageCounts = BTreeMap<String, u64>;

/// False for the retouch spots and the geometry controls: the retouch and crop tools edit them, so the panel never
/// shows, pins, counts or suggests them. `edit::panel()` still lists them, because the tools read their labels and ranges there.
fn in_panel(c: &PanelControl) -> bool {
    !matches!(c.kind, ControlKind::Retouch) && !c.id.starts_with("geometry.")
}

/// Whether pins, "More" and promotion apply to a section: only when it has a default front control. The others (Detail,
/// Effects, Optics) always show everything, and a pin stored for one of their controls is kept and ignored.
fn adapts(section: &PanelSection) -> bool {
    section.controls.iter().any(|c| in_panel(c) && c.front)
}

/// Every group control (not `strength`) in table order, with its label.
fn table() -> Vec<(String, String)> {
    panel()
        .sections
        .into_iter()
        .flat_map(|s| s.controls)
        .filter(in_panel)
        .map(|c| (c.id, c.label))
        .collect()
}

/// The top-level control that owns `id`: the control itself, or the one whose `fields` list it
/// (`basic.hsl.red.h` → `basic.hsl`, `basic.wb_pick` → `wb_picker`). `strength`, the retouch
/// spots, geometry and unknown ids have none.
fn owner(id: &str) -> Option<String> {
    panel()
        .sections
        .into_iter()
        .flat_map(|s| s.controls)
        .find(|c| in_panel(c) && (c.id == id || c.fields.iter().any(|f| f == id)))
        .map(|c| c.id)
}

/// Appends the ids not yet in `list`, once each.
fn append(list: &[String], ids: &[String]) -> Vec<String> {
    let mut out = list.to_vec();
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

fn without(list: &[String], ids: &[String]) -> Vec<String> {
    list.iter().filter(|x| !ids.contains(x)).cloned().collect()
}

/// Front controls of a section: its default ones in table order minus `hidden`, then its others in
/// `pinned` order (a re-pinned default goes back to its own slot, S10-A43).
pub fn front_ids(section: &PanelSection, l: &PanelLayout) -> Vec<String> {
    let mut out: Vec<String> = section
        .controls
        .iter()
        .filter(|c| in_panel(c) && c.front && !l.hidden.contains(&c.id))
        .map(|c| c.id.clone())
        .collect();
    for id in &l.pinned {
        let extra = section
            .controls
            .iter()
            .any(|c| in_panel(c) && &c.id == id && !c.front);
        if extra && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// The rest of the section in table order: what "More" opens.
pub fn more_ids(section: &PanelSection, l: &PanelLayout) -> Vec<String> {
    let front = front_ids(section, l);
    section
        .controls
        .iter()
        .filter(|c| in_panel(c))
        .map(|c| c.id.clone())
        .filter(|id| !front.contains(id))
        .collect()
}

/// A section's display lists. "More" is a second fold, so it only appears when it hides two or more
/// controls behind at least one front control; otherwise the whole section is at the front (owner, 2026-12-14).
/// A section that does not adapt is all front, in table order.
pub fn section_layout(section: &PanelSection, l: &PanelLayout) -> SectionLayout {
    let none = PanelLayout::default();
    let l = if adapts(section) { l } else { &none };
    let mut front = front_ids(section, l);
    let mut more = more_ids(section, l);
    if more.len() == 1 || front.is_empty() {
        front.append(&mut more);
    }
    SectionLayout {
        id: section.id.clone(),
        front,
        more,
    }
}

pub fn pin(l: &PanelLayout, id: &str) -> PanelLayout {
    let id = [id.to_string()];
    PanelLayout {
        pinned: append(&l.pinned, &id),
        hidden: without(&l.hidden, &id),
        ..l.clone()
    }
}

pub fn unpin(l: &PanelLayout, id: &str) -> PanelLayout {
    let id = [id.to_string()];
    PanelLayout {
        pinned: without(&l.pinned, &id),
        hidden: append(&l.hidden, &id),
        ..l.clone()
    }
}

/// Every group control is pinned and nothing is hidden.
pub fn show_everything(l: &PanelLayout) -> PanelLayout {
    let ids: Vec<String> = table().into_iter().map(|(id, _)| id).collect();
    PanelLayout {
        pinned: append(&l.pinned, &ids),
        hidden: vec![],
        ..l.clone()
    }
}

/// The three lists empty and `reset_gen` one higher, so other devices zero their counts.
pub fn reset_layout(l: &PanelLayout) -> PanelLayout {
    PanelLayout {
        pinned: vec![],
        hidden: vec![],
        promoted: vec![],
        reset_gen: l.reset_gen.saturating_add(1),
    }
}

pub fn promote(l: &PanelLayout, ids: &[String]) -> PanelLayout {
    PanelLayout {
        promoted: append(&l.promoted, ids),
        pinned: append(&l.pinned, ids),
        ..l.clone()
    }
}

/// Undo of a promotion: the ids go to `hidden`, so they are never promoted again (S10-A26).
pub fn undo_promotion(l: &PanelLayout, ids: &[String]) -> PanelLayout {
    PanelLayout {
        pinned: without(&l.pinned, ids),
        promoted: without(&l.promoted, ids),
        hidden: append(&l.hidden, ids),
        ..l.clone()
    }
}

/// The More controls to promote, in the sections that adapt: count >= 3, not hidden, pinned or promoted before; highest
/// count first, ties in table order, at most two.
pub fn to_promote(l: &PanelLayout, counts: &UsageCounts) -> Vec<String> {
    let mut rows: Vec<(u64, usize, String)> = panel()
        .sections
        .into_iter()
        .filter(adapts)
        .flat_map(|s| s.controls)
        .filter(|c| in_panel(c) && !c.front)
        .enumerate()
        .filter_map(|(order, PanelControl { id, .. })| {
            let n = counts.get(&id).copied().unwrap_or(0);
            let known =
                l.hidden.contains(&id) || l.pinned.contains(&id) || l.promoted.contains(&id);
            (n >= PROMOTE_AT && !known).then_some((n, order, id))
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    rows.into_iter().take(PROMOTE_MAX).map(|r| r.2).collect()
}

/// "Added Whites and Clarity to the panel because you use them often."
pub fn promotion_text(ids: &[String]) -> String {
    let table = table();
    let names: Vec<&str> = ids
        .iter()
        .map(|id| {
            table
                .iter()
                .find(|(t, _)| t == id)
                .map_or(id.as_str(), |(_, label)| label.as_str())
        })
        .collect();
    let them = if names.len() == 1 { "it" } else { "them" };
    format!(
        "Added {} to the panel because you use {them} often.",
        names.join(" and ")
    )
}

/// Rank panel controls by descending count, breaking ties by panel table order, capped at `SUGGESTED_MAX`.
pub fn rank_suggested(counts: &UsageCounts) -> Vec<String> {
    let mut rows: Vec<(u64, usize, String)> = table()
        .into_iter()
        .enumerate()
        .filter_map(|(order, (id, _))| {
            if id == "auto" {
                return None;
            }
            let n = counts.get(&id).copied().unwrap_or(0);
            (n > 0).then_some((n, order, id))
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    rows.into_iter().take(SUGGESTED_MAX).map(|r| r.2).collect()
}

fn collect_leaves(prefix: &str, v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                let p = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                collect_leaves(&p, x, out);
            }
        }
        _ => out.push(prefix.to_string()),
    }
}

/// Top-level panel control ids set in `doc` (after canonical pruning, once per control).
fn doc_controls(doc: &EditDoc) -> BTreeSet<String> {
    let canon = doc.canonical();
    let Ok(root) = serde_json::to_value(&canon) else {
        return BTreeSet::new();
    };
    let mut leaves = Vec::new();
    if let Some(ops) = root.get("ops").and_then(Value::as_array) {
        for op in ops {
            collect_leaves("", op, &mut leaves);
        }
    }
    if let Some(n) = root.get("normalize") {
        collect_leaves("normalize", n, &mut leaves);
    }
    leaves.iter().filter_map(|leaf| owner(leaf)).collect()
}

/// Top 4 suggested controls for a trip folder: counts controls set across the folder's edited
/// photos, falling back to device-wide `control_usage` when fewer than `SUGGESTED_MIN_EDITED`
/// photos are edited (or when `folder` is `None` / no op controls are set).
pub fn panel_suggested(lib: &Library, folder: Option<FolderId>) -> Result<Vec<String>, EditError> {
    if let Some(fid) = folder {
        let docs: Vec<String> = lib.with(|c| {
            let mut stmt = c.prepare(
                "SELECT DISTINCT s.hash, s.doc_json
                 FROM paths p
                 JOIN state s ON s.hash = p.hash
                 WHERE p.folder_id = ?1 AND s.doc_json IS NOT NULL",
            )?;
            let rows = stmt
                .query_map([fid], |r| r.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })?;
        let implicit_json = implicit().to_canonical_json();
        let mut edited = 0usize;
        let mut trip_counts = UsageCounts::new();
        for raw in &docs {
            if let Ok(Loaded::Current(doc)) = EditDoc::parse(raw) {
                if doc.to_canonical_json() != implicit_json {
                    edited += 1;
                    for ctrl in doc_controls(&doc) {
                        *trip_counts.entry(ctrl).or_insert(0) += 1;
                    }
                }
            }
        }
        if edited >= SUGGESTED_MIN_EDITED && !trip_counts.is_empty() {
            return Ok(rank_suggested(&trip_counts));
        }
    }
    let counts: UsageCounts = lib
        .local_setting("control_usage")?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    Ok(rank_suggested(&counts))
}

impl Library {
    /// Top 4 suggested controls for a trip folder, falling back to device-wide `control_usage`.
    pub fn panel_suggested(&self, folder: Option<FolderId>) -> Result<Vec<String>, EditError> {
        panel_suggested(self, folder)
    }
}

/// One section's layout: front ids, then More ids, both in display order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SectionLayout {
    pub id: String,
    pub front: Vec<String>,
    pub more: Vec<String>,
}

/// What the panel shows. `notice` is handed out once; its Undo is `PanelChange::Undo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PanelState {
    pub sections: Vec<SectionLayout>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PanelChange {
    Pin,
    Unpin,
    ShowEverything,
    ResetLayout,
    /// Undoes the last notice's change.
    Undo,
}

#[derive(Debug, Clone)]
enum Undo {
    Promotion(Vec<String>),
    Restore {
        stored: PanelLayout,
        shown: PanelLayout,
        counts: UsageCounts,
        gen: u32,
    },
}

/// One app run (S10 §2.4): the layout read once at the start plus this run's changes, the counts,
/// and the controls already counted. Hand changes are also applied to a fresh read of the stored
/// layout, so additions from another device survive (S10-A45).
#[derive(Debug, Default)]
pub struct PanelRun {
    started: bool,
    layout: PanelLayout,
    counts: UsageCounts,
    gen: u32,
    recorded: BTreeSet<String>,
    notice: Option<String>,
    undo: Option<Undo>,
}

fn stored(lib: &Library) -> Result<PanelLayout, ExportError> {
    let s = lib.settings()?;
    Ok(s.get("panel_layout")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default())
}

/// Applies `change` to a fresh read of the stored layout and writes it. Returns the layout as it
/// was and the keys that changed.
fn update_stored(
    lib: &Library,
    change: impl Fn(&PanelLayout) -> PanelLayout,
) -> Result<(PanelLayout, Vec<String>), ExportError> {
    let before = stored(lib)?;
    let keys = lib.set_setting(Setting::PanelLayout(change(&before)))?;
    Ok((before, keys))
}

fn save_counts(lib: &Library, counts: &UsageCounts, gen: u32) -> Result<(), ExportError> {
    lib.set_local_setting("control_usage", &json!(counts))?;
    lib.set_local_setting("control_usage_gen", &json!(gen))?;
    Ok(())
}

impl PanelRun {
    /// The panel, starting the run on the first call: a reset on another device zeroes this
    /// device's counts, then often-used controls are promoted with a notice. Returns the synced
    /// keys that changed.
    pub fn state(&mut self, lib: &Library) -> Result<(PanelState, Vec<String>), ExportError> {
        let keys = self.start(lib)?;
        Ok((self.view(), keys))
    }

    /// Starts the run once; the notice waits for the next `state` or `change`.
    fn start(&mut self, lib: &Library) -> Result<Vec<String>, ExportError> {
        let mut keys = vec![];
        if !self.started {
            let start = stored(lib)?;
            let gen = lib.local_setting("control_usage_gen")?;
            self.gen = gen
                .as_ref()
                .and_then(Value::as_u64)
                .and_then(|g| u32::try_from(g).ok())
                .unwrap_or(0);
            self.counts = lib
                .local_setting("control_usage")?
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if start.reset_gen != self.gen {
                self.counts.clear();
                self.gen = start.reset_gen;
                save_counts(lib, &self.counts, self.gen)?;
            }
            let ids = to_promote(&start, &self.counts);
            self.layout = start;
            if !ids.is_empty() {
                self.layout = promote(&self.layout, &ids);
                keys = update_stored(lib, |l| promote(l, &ids))?.1;
                self.notice = Some(promotion_text(&ids));
                self.undo = Some(Undo::Promotion(ids));
            }
            self.started = true;
        }
        Ok(keys)
    }

    /// The display lists, and the notice once.
    fn view(&mut self) -> PanelState {
        PanelState {
            sections: panel()
                .sections
                .iter()
                .map(|s| section_layout(s, &self.layout))
                .collect(),
            notice: self.notice.take(),
        }
    }

    /// A change from the panel menu, a row's Pin/Unpin, or Undo on a notice. `id` is the control
    /// for Pin and Unpin.
    pub fn change(
        &mut self,
        lib: &Library,
        change: PanelChange,
        id: &str,
    ) -> Result<(PanelState, Vec<String>), ExportError> {
        if matches!(change, PanelChange::Pin | PanelChange::Unpin) && id.is_empty() {
            return Err(super::arg("id", "pin and unpin need a control").into());
        }
        let mut keys = self.start(lib)?;
        match change {
            PanelChange::Pin => keys.extend(self.hand(lib, |l| pin(l, id))?),
            PanelChange::Unpin => keys.extend(self.hand(lib, |l| unpin(l, id))?),
            PanelChange::ShowEverything | PanelChange::ResetLayout => {
                let show = change == PanelChange::ShowEverything;
                let (shown, counts, gen) = (self.layout.clone(), self.counts.clone(), self.gen);
                let bulk: fn(&PanelLayout) -> PanelLayout =
                    if show { show_everything } else { reset_layout };
                let (stored, k) = update_stored(lib, bulk)?;
                keys.extend(k);
                if show {
                    self.layout = show_everything(&shown);
                    self.notice = Some("Every control is now in the panel.".into());
                } else {
                    // The lists, the generation and this device's counts, in one step.
                    self.layout = PanelLayout {
                        reset_gen: stored.reset_gen.saturating_add(1),
                        ..reset_layout(&shown)
                    };
                    self.counts.clear();
                    self.gen = self.layout.reset_gen;
                    save_counts(lib, &self.counts, self.gen)?;
                    self.notice = Some("The panel is back to its default layout.".into());
                }
                self.undo = Some(Undo::Restore {
                    stored,
                    shown,
                    counts,
                    gen,
                });
            }
            PanelChange::Undo => match self.undo.take() {
                Some(Undo::Promotion(ids)) => {
                    keys.extend(self.hand(lib, |l| undo_promotion(l, &ids))?)
                }
                Some(Undo::Restore {
                    stored,
                    shown,
                    counts,
                    gen,
                }) => {
                    keys.extend(lib.set_setting(Setting::PanelLayout(stored))?);
                    self.layout = shown;
                    self.counts = counts;
                    self.gen = gen;
                    save_counts(lib, &self.counts, self.gen)?;
                }
                None => {}
            },
        }
        Ok((self.view(), keys))
    }

    /// A hand change: shown at once, and applied to the fresh stored layout.
    fn hand(
        &mut self,
        lib: &Library,
        change: impl Fn(&PanelLayout) -> PanelLayout,
    ) -> Result<Vec<String>, ExportError> {
        self.layout = change(&self.layout);
        Ok(update_stored(lib, change)?.1)
    }

    /// Controls changed and committed through the panel: each count goes up once per run
    /// (S10-A22). Ids outside the table and its fields are ignored. Returns the synced keys a run
    /// start changed.
    pub fn used(&mut self, lib: &Library, ids: &[String]) -> Result<Vec<String>, ExportError> {
        let keys = self.start(lib)?;
        let mut changed = false;
        for id in ids {
            let Some(owner) = owner(id) else { continue };
            if self.recorded.insert(owner.clone()) {
                *self.counts.entry(owner).or_insert(0) += 1;
                changed = true;
            }
        }
        if changed {
            lib.set_local_setting("control_usage", &json!(self.counts))?;
        }
        Ok(keys)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn section(id: &str) -> PanelSection {
        panel().sections.into_iter().find(|s| s.id == id).unwrap()
    }
    fn s(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|x| x.to_string()).collect()
    }

    /// S10-A20, A43, A44: first-run fronts, pins in pinned order, a re-pinned default in its slot,
    /// unknown ids kept but not shown.
    #[test]
    fn s10_a20_front_and_more() {
        let l = PanelLayout::default();
        assert_eq!(
            front_ids(&section("light"), &l),
            s(&[
                "auto",
                "basic.exposure_ev",
                "basic.contrast",
                "basic.highlights",
                "basic.shadows",
                "normalize.subject_lift"
            ])
        );
        let wb = section_layout(&section("wb"), &l);
        assert_eq!(
            wb.front,
            s(&["basic.wb_preset", "wb_picker", "basic.temp", "basic.tint"])
        );
        assert!(wb.more.is_empty());
        assert_eq!(front_ids(&section("colour"), &l), s(&["basic.vibrance"]));
        assert!(front_ids(&section("detail"), &l).is_empty());
        let l = pin(&pin(&unpin(&l, "basic.contrast"), "zzz"), "basic.blacks");
        let l = pin(&pin(&l, "basic.whites"), "basic.contrast");
        assert_eq!(
            front_ids(&section("light"), &l),
            s(&[
                "auto",
                "basic.exposure_ev",
                "basic.contrast",
                "basic.highlights",
                "basic.shadows",
                "normalize.subject_lift",
                "basic.blacks",
                "basic.whites"
            ])
        );
        assert!(l.pinned.contains(&"zzz".to_string()));
        assert_eq!(more_ids(&section("light"), &l), s(&["basic.skew", "curve"]));
    }

    /// S10-A20: no section shows a More of one control, or a More with nothing in front of it.
    #[test]
    fn s10_a20_single_more_is_shown() {
        let l = PanelLayout::default();
        for sec in &panel().sections {
            let lay = section_layout(sec, &l);
            assert_ne!(lay.more.len(), 1, "{}", sec.id);
            assert!(lay.more.is_empty() || !lay.front.is_empty(), "{}", sec.id);
            let mut all = lay.front.clone();
            all.extend(lay.more.clone());
            let shown = sec.controls.iter().filter(|c| in_panel(c)).count();
            assert_eq!(all.len(), shown, "{}", sec.id);
        }
        let mut one = section("light");
        one.controls.retain(|c| c.front || c.id == "curve");
        let lay = section_layout(&one, &l);
        assert!(lay.more.is_empty());
        assert_eq!(lay.front.last().map(String::as_str), Some("curve"));
        let lay = section_layout(&section("detail"), &l);
        assert!(lay.more.is_empty());
        assert_eq!(lay.front.len(), section("detail").controls.len());
    }

    /// S10 §2.2: the retouch and crop tools own the spots and geometry, so no layout, pin, count or suggestion holds
    /// them; a pin stored before that is ignored.
    #[test]
    fn s10_a20_a28_tool_controls_are_not_in_the_panel() {
        let geo = section("geometry");
        let mut ids: Vec<String> = geo.controls.iter().map(|c| c.id.clone()).collect();
        assert!(ids.contains(&"geometry.flip_h".to_string())); // the crop tool still reads them
        ids.push("retouch.spots".into());
        let old = PanelLayout {
            pinned: ids.clone(),
            ..Default::default()
        };
        for l in [&PanelLayout::default(), &old] {
            assert!(front_ids(&geo, l).is_empty() && more_ids(&geo, l).is_empty());
        }
        let all = show_everything(&PanelLayout::default()).pinned;
        assert!(!all.is_empty() && ids.iter().all(|id| !all.contains(id)));
        let counts: UsageCounts = ids.iter().map(|id| (id.clone(), 9)).collect();
        assert!(rank_suggested(&counts).is_empty());
        assert!(to_promote(&PanelLayout::default(), &counts).is_empty());
        let mut d = EditDoc::default();
        d.set("geometry.rotate", "90").unwrap();
        d.add_spot(crate::edit::Spot {
            kind: crate::edit::SpotKind::RedEye,
            x: 0.5,
            y: 0.5,
            r: 0.01,
            feather: 0.5,
            sx: None,
            sy: None,
        })
        .unwrap();
        assert!(doc_controls(&d).is_empty());
        d.set("subject_lift", "0.4").unwrap();
        assert_eq!(
            doc_controls(&d).into_iter().collect::<Vec<_>>(),
            s(&["normalize.subject_lift"])
        );
    }

    /// S10-A20, A27: a section with no default front control shows everything in table order whatever is pinned or hidden,
    /// and nothing in it is promoted. The stored pins stay.
    #[test]
    fn s10_a20_a27_fixed_sections_ignore_pins() {
        let old = PanelLayout {
            pinned: s(&["detail.clarity", "effects.fade"]),
            hidden: s(&["detail.sharpen.amount"]),
            ..Default::default()
        };
        for id in ["detail", "effects", "optics"] {
            let sec = section(id);
            let lay = section_layout(&sec, &old);
            let all: Vec<String> = sec.controls.iter().map(|c| c.id.clone()).collect();
            assert_eq!((lay.front, lay.more), (all, vec![]), "{id}");
        }
        let counts: UsageCounts = ["detail.dehaze", "effects.vignette", "optics.distortion"]
            .map(|id| (id.to_string(), 9))
            .into();
        assert!(to_promote(&old, &counts).is_empty());
        let next = pin(&old, "basic.whites");
        assert_eq!(
            next.pinned,
            s(&["detail.clarity", "effects.fade", "basic.whites"])
        );
        assert_eq!(next.hidden, old.hidden);
    }

    /// S10-A23..A26: count >= 3, at most two, highest first then table order; undo hides them.
    #[test]
    fn s10_a23_promotion() {
        let l = PanelLayout::default();
        let counts: UsageCounts = [
            ("detail.clarity", 9),
            ("basic.saturation", 5),
            ("basic.whites", 5),
            ("basic.blacks", 9),
            ("basic.exposure_ev", 9),
            ("effects.fade", 2),
        ]
        .into_iter()
        .map(|(k, n)| (k.to_string(), n))
        .collect();
        let ids = to_promote(&l, &counts);
        assert_eq!(ids, s(&["basic.blacks", "basic.whites"]));
        assert_eq!(
            promotion_text(&ids),
            "Added Blacks and Whites to the panel because you use them often."
        );
        assert_eq!(
            promotion_text(&s(&["basic.blacks"])),
            "Added Blacks to the panel because you use it often."
        );
        let p = promote(&l, &ids);
        assert_eq!(to_promote(&p, &counts), s(&["basic.saturation"]));
        let u = undo_promotion(&p, &ids);
        assert_eq!(u.hidden, ids);
        assert!(u.pinned.is_empty() && u.promoted.is_empty());
        assert_eq!(to_promote(&u, &counts), s(&["basic.saturation"]));
    }

    #[test]
    fn show_and_reset() {
        let l = unpin(&PanelLayout::default(), "auto");
        let all = show_everything(&l);
        assert!(all.hidden.is_empty());
        assert_eq!(all.pinned.len(), table().len());
        assert!(!all.pinned.contains(&"strength".to_string()));
        let r = reset_layout(&all);
        assert_eq!((r.pinned.len(), r.reset_gen), (0, 1));
    }

    #[test]
    fn panel_suggested_trip_and_fallback() {
        use super::super::Origin;
        use std::sync::atomic::AtomicBool;

        let root =
            std::env::temp_dir().join(format!("rawflow-panel-suggested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let trip_a = root.join("trip_a");
        let trip_b = root.join("trip_b");
        std::fs::create_dir_all(&trip_a).unwrap();
        std::fs::create_dir_all(&trip_b).unwrap();
        for i in 0..6 {
            std::fs::write(trip_a.join(format!("A{i}.ARW")), format!("raw-a-{i}")).unwrap();
        }
        std::fs::write(trip_b.join("B0.ARW"), b"raw-b-0").unwrap();

        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        let fid_a = lib.add_folder(&trip_a).unwrap();
        let fid_b = lib.add_folder(&trip_b).unwrap();
        lib.scan(fid_a, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        lib.scan(fid_b, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        lib.hash_pending(20, &[], &|_, _| {}, &|_| {}, &AtomicBool::new(false))
            .unwrap();

        // Seed device-wide control_usage for fallback verification.
        lib.set_local_setting(
            "control_usage",
            &json!({
                "effects.vignette": 10,
                "effects.fade": 8,
                "detail.dehaze": 6,
                "basic.blacks": 4,
                "basic.whites": 2,
            }),
        )
        .unwrap();

        let hashes: Vec<String> = (0..6)
            .map(|i| {
                lib.ensure_hashed(&trip_a.join(format!("A{i}.ARW")))
                    .unwrap()
            })
            .collect();

        // Fewer than 5 edited photos in trip_a -> falls back to device-wide control_usage.
        for (idx, h) in hashes.iter().take(4).enumerate() {
            let mut d = implicit();
            d.set("basic.exposure_ev", "0.5").unwrap();
            if idx < 3 {
                d.set("basic.shadows", "20").unwrap();
            }
            if idx < 2 {
                d.set("detail.clarity", "15").unwrap();
            }
            if idx < 1 {
                d.set("basic.temp", "10").unwrap();
            }
            lib.commit(h, &d, Origin::Edit, None).unwrap();
        }
        assert_eq!(
            lib.panel_suggested(Some(fid_a)).unwrap(),
            s(&[
                "effects.vignette",
                "effects.fade",
                "detail.dehaze",
                "basic.blacks"
            ])
        );

        // 5th edited photo crosses the threshold -> uses trip_a's top 4 controls.
        let mut d5 = implicit();
        d5.set("basic.exposure_ev", "-0.3").unwrap();
        d5.set("basic.shadows", "10").unwrap();
        d5.set("detail.clarity", "20").unwrap();
        d5.set("basic.temp", "-5").unwrap();
        d5.set("basic.contrast", "12").unwrap();
        lib.commit(&hashes[4], &d5, Origin::Edit, None).unwrap();

        // Counts in trip_a: exposure_ev=5, shadows=4, clarity=3, temp=2, contrast=1.
        assert_eq!(
            lib.panel_suggested(Some(fid_a)).unwrap(),
            s(&[
                "basic.exposure_ev",
                "basic.shadows",
                "detail.clarity",
                "basic.temp"
            ])
        );

        // Other trip folder and None still fall back to device-wide control_usage.
        assert_eq!(
            lib.panel_suggested(Some(fid_b)).unwrap(),
            s(&[
                "effects.vignette",
                "effects.fade",
                "detail.dehaze",
                "basic.blacks"
            ])
        );
        assert_eq!(
            lib.panel_suggested(None).unwrap(),
            s(&[
                "effects.vignette",
                "effects.fade",
                "detail.dehaze",
                "basic.blacks"
            ])
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
