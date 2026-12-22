// SPDX-License-Identifier: GPL-3.0-or-later
//! Local clipboard history (`clipboard` local key): up to 10 copied edit documents, up to 5 pinned,
//! ordered pinned first then most recent first. Never synced.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::{arg, now, Library};
use crate::edit::{panel, EditDoc, EditError, IMPLICIT_PRESET};
use crate::presets;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Maximum number of entries kept in the local clipboard history.
pub const CLIPBOARD_MAX: usize = 10;
/// Maximum number of pinned entries in the local clipboard history.
pub const CLIPBOARD_MAX_PINNED: usize = 5;
/// Longest accepted `source`, so a hand-edited setting cannot store junk (a BLAKE3 hash is 64 characters).
const SOURCE_MAX_CHARS: usize = 128;

/// One entry in the local clipboard history (`clipboard` local setting).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClipboardEntry {
    pub label: String,
    pub time: String,
    pub doc: EditDoc,
    #[serde(default)]
    pub pinned: bool,
    // BLAKE3 hash of the photo the edit was copied from; absent in entries stored before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<String>,
}

/// Validates a full clipboard list (used by `check_local` for the `"clipboard"` local key).
pub(crate) fn validate_entries(entries: &[ClipboardEntry]) -> bool {
    entries.len() <= CLIPBOARD_MAX
        && entries.iter().filter(|e| e.pinned).count() <= CLIPBOARD_MAX_PINNED
        && entries.iter().all(|e| {
            e.doc.validate().is_ok()
                && e.source
                    .as_ref()
                    .is_none_or(|s| s.chars().count() <= SOURCE_MAX_CHARS)
        })
}

/// Canonical order: pinned first, then unpinned, each group most recent first.
/// Uses a stable sort so ties within the same second preserve insertion / recency order.
fn sort_entries(entries: &mut [ClipboardEntry]) {
    entries.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.time.cmp(&a.time)));
}

/// Label for a copied edit: preset name (if non-implicit) or first changed control, plus photo name.
pub fn clipboard_label(doc: &EditDoc, photo_name: &str) -> String {
    let canon = doc.canonical();
    let preset_name = |r: &str| -> String {
        let id = r.split('@').next().unwrap_or(r);
        presets::cached()
            .get(id)
            .map_or_else(|| id.to_string(), |l| l.preset.name.clone())
    };
    let desc = if let Some(r) = doc.preset.as_deref().filter(|&r| r != IMPLICIT_PRESET) {
        preset_name(r)
    } else if let Some(ctrl) = panel()
        .sections
        .iter()
        .flat_map(|s| &s.controls)
        .find(|c| c.fields.iter().any(|f| canon.get_value(f).is_some()))
    {
        ctrl.label.clone()
    } else if canon
        .normalize
        .as_ref()
        .and_then(|n| n.subject_lift)
        .is_some_and(|v| v != 0.0)
    {
        "Subject light".to_string()
    } else if let Some(r) = doc.preset.as_deref() {
        preset_name(r)
    } else {
        "Edits".to_string()
    };
    let name = photo_name.trim();
    if name.is_empty() {
        desc
    } else {
        format!("{desc} · {name}")
    }
}

impl Library {
    /// Lists the clipboard history entries: pinned first, then most recent first.
    pub fn clipboard_list(&self) -> Result<Vec<ClipboardEntry>, EditError> {
        let mut entries: Vec<ClipboardEntry> = self
            .local_setting("clipboard")?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        sort_entries(&mut entries);
        Ok(entries)
    }

    fn save_clipboard(&self, entries: &[ClipboardEntry]) -> Result<(), EditError> {
        self.set_local_setting("clipboard", &json!(entries))
    }

    /// Adds an edit document to the clipboard history, de-duping identical documents by moving
    /// them to the top (preserving pinned status) and capping the list at `CLIPBOARD_MAX`.
    /// When `label` is `None` or blank, derives one via [`clipboard_label`]. `source` is the hash of the
    /// photo copied from; it replaces the one of an identical document.
    pub fn clipboard_add(
        &self,
        label: Option<&str>,
        photo_name: Option<&str>,
        source: Option<&str>,
        doc: &EditDoc,
    ) -> Result<Vec<ClipboardEntry>, EditError> {
        doc.validate()?;
        let canon_doc = doc.canonical();
        let canon_json = canon_doc.to_canonical_json();
        let resolved_label = match label.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s.to_string(),
            None => clipboard_label(&canon_doc, photo_name.unwrap_or("")),
        };
        let mut entries = self.clipboard_list()?;
        let mut pinned = false;
        if let Some(pos) = entries
            .iter()
            .position(|e| e.doc.to_canonical_json() == canon_json)
        {
            pinned = entries.remove(pos).pinned;
        }
        entries.insert(
            0,
            ClipboardEntry {
                label: resolved_label,
                time: now(),
                doc: canon_doc,
                pinned,
                source: source.map(str::to_string),
            },
        );
        sort_entries(&mut entries);
        while entries.len() > CLIPBOARD_MAX {
            entries.pop();
        }
        self.save_clipboard(&entries)?;
        Ok(entries)
    }

    /// Pins the clipboard entry at `index`. Fails with `E_ARG` if `index` is out of bounds or
    /// `CLIPBOARD_MAX_PINNED` entries are already pinned.
    pub fn clipboard_pin(&self, index: usize) -> Result<Vec<ClipboardEntry>, EditError> {
        let mut entries = self.clipboard_list()?;
        let Some(already_pinned) = entries.get(index).map(|e| e.pinned) else {
            return Err(arg("index", "clipboard entry does not exist"));
        };
        if already_pinned {
            return Ok(entries);
        }
        if entries.iter().filter(|e| e.pinned).count() >= CLIPBOARD_MAX_PINNED {
            return Err(arg(
                "clipboard",
                "at most 5 clipboard entries can be pinned",
            ));
        }
        if let Some(e) = entries.get_mut(index) {
            e.pinned = true;
        }
        sort_entries(&mut entries);
        self.save_clipboard(&entries)?;
        Ok(entries)
    }

    /// Unpins the clipboard entry at `index`. Fails with `E_ARG` if `index` is out of bounds.
    pub fn clipboard_unpin(&self, index: usize) -> Result<Vec<ClipboardEntry>, EditError> {
        let mut entries = self.clipboard_list()?;
        let Some(e) = entries.get_mut(index) else {
            return Err(arg("index", "clipboard entry does not exist"));
        };
        if !e.pinned {
            return Ok(entries);
        }
        e.pinned = false;
        sort_entries(&mut entries);
        self.save_clipboard(&entries)?;
        Ok(entries)
    }

    /// Removes the clipboard entry at `index`. Fails with `E_ARG` if `index` is out of bounds.
    pub fn clipboard_remove(&self, index: usize) -> Result<Vec<ClipboardEntry>, EditError> {
        let mut entries = self.clipboard_list()?;
        if index >= entries.len() {
            return Err(arg("index", "clipboard entry does not exist"));
        }
        entries.remove(index);
        self.save_clipboard(&entries)?;
        Ok(entries)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn temp_lib(tag: &str) -> (Library, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("rawflow-clipboard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        (lib, root)
    }

    fn doc_ev(ev: f64) -> EditDoc {
        let mut d = EditDoc::default();
        d.set("basic.exposure_ev", &format!("{ev}")).unwrap();
        d
    }

    #[test]
    fn cap_ten_dedup_ordering_and_persistence() {
        let (lib, root) = temp_lib("cap-order");
        assert!(lib.clipboard_list().unwrap().is_empty());

        // Add 12 distinct entries -> capped at 10, newest first.
        for i in 0..12 {
            let ev = (i as f64 - 5.0) * 0.2;
            lib.clipboard_add(Some(&format!("E{i}")), None, None, &doc_ev(ev))
                .unwrap();
        }
        let list = lib.clipboard_list().unwrap();
        assert_eq!(list.len(), CLIPBOARD_MAX);
        assert_eq!(list[0].label, "E11");
        assert_eq!(list[9].label, "E2");

        // Re-adding an identical doc de-dups and moves it to the top.
        let dup = doc_ev((4.0 - 5.0) * 0.2); // E4
        let list = lib
            .clipboard_add(Some("E4 again"), None, None, &dup)
            .unwrap();
        assert_eq!(list.len(), CLIPBOARD_MAX);
        assert_eq!(list[0].label, "E4 again");
        assert_eq!(
            list.iter()
                .filter(|e| e.doc.to_canonical_json() == dup.to_canonical_json())
                .count(),
            1
        );

        // Pin entry at index 5 -> moves into pinned section at the front.
        let target_label = list[5].label.clone();
        let list = lib.clipboard_pin(5).unwrap();
        assert!(list[0].pinned);
        assert_eq!(list[0].label, target_label);
        assert!(!list[1].pinned);

        // Adding another new entry keeps pinned entry first and drops oldest unpinned, never pinned.
        let list = lib
            .clipboard_add(Some("E_new"), None, None, &doc_ev(2.5))
            .unwrap();
        assert_eq!(list.len(), CLIPBOARD_MAX);
        assert!(list[0].pinned);
        assert_eq!(list[0].label, target_label);
        assert_eq!(list[1].label, "E_new");

        // Persistence across reopening the library.
        drop(lib);
        let reopened = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        let persisted = reopened.clipboard_list().unwrap();
        assert_eq!(persisted, list);

        // Unpin and remove.
        let after_unpin = reopened.clipboard_unpin(0).unwrap();
        assert!(after_unpin.iter().all(|e| !e.pinned));
        let after_remove = reopened.clipboard_remove(0).unwrap();
        assert_eq!(after_remove.len(), CLIPBOARD_MAX - 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pin_cap_five_rejects_sixth_with_clear_error() {
        let (lib, root) = temp_lib("pin-cap");
        for i in 0..7 {
            lib.clipboard_add(Some(&format!("P{i}")), None, None, &doc_ev(i as f64 * 0.3))
                .unwrap();
        }
        // Pin 5 entries (each pin moves the entry into the pinned prefix, so index 5 is always unpinned).
        for _ in 0..CLIPBOARD_MAX_PINNED {
            let list = lib.clipboard_pin(5).unwrap();
            assert!(list.iter().filter(|e| e.pinned).count() <= CLIPBOARD_MAX_PINNED);
        }
        let list = lib.clipboard_list().unwrap();
        assert_eq!(
            list.iter().filter(|e| e.pinned).count(),
            CLIPBOARD_MAX_PINNED
        );
        assert!(!list[5].pinned);

        // Sixth pin returns a clear E_ARG error.
        let err = lib.clipboard_pin(5).unwrap_err();
        assert_eq!(err.code(), "E_ARG");
        assert!(
            err.to_string().contains("5"),
            "error should clearly state the 5-pin cap: {err}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn source_is_stored_replaced_and_optional() {
        let (lib, root) = temp_lib("source");
        let list = lib
            .clipboard_add(None, Some("A.ARW"), Some("aaaa"), &doc_ev(1.0))
            .unwrap();
        assert_eq!(list[0].source.as_deref(), Some("aaaa"));

        // The same document copied from another photo: one entry, the new source.
        let list = lib
            .clipboard_add(None, Some("B.ARW"), Some("bbbb"), &doc_ev(1.0))
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source.as_deref(), Some("bbbb"));
        assert_eq!(lib.clipboard_list().unwrap(), list);

        // A list stored before `source` existed still loads, and is written back without the key.
        let old = json!([{ "label": "Old", "time": "2026-01-01T00:00:00Z", "doc": doc_ev(1.0), "pinned": true }]);
        lib.set_local_setting("clipboard", &old).unwrap();
        let list = lib.clipboard_list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source, None);
        assert_eq!(json!(list), old);

        let mut long = list;
        long[0].source = Some("a".repeat(SOURCE_MAX_CHARS));
        assert!(validate_entries(&long));
        long[0].source = Some("a".repeat(SOURCE_MAX_CHARS + 1));
        assert!(!validate_entries(&long));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn label_uses_preset_or_first_changed_control_and_photo_name() {
        let mut with_preset = EditDoc::default();
        with_preset.set("preset", "true-natural@1.0.0").unwrap();
        with_preset.set("basic.contrast", "20").unwrap();
        assert_eq!(
            clipboard_label(&with_preset, "DSC0001.ARW"),
            "Contrast · DSC0001.ARW"
        );

        let mut custom_preset = EditDoc::default();
        custom_preset.set("preset", "warm-sunset@1.0.0").unwrap();
        custom_preset.set("basic.contrast", "20").unwrap();
        assert_eq!(
            clipboard_label(&custom_preset, "DSC0002.ARW"),
            "warm-sunset · DSC0002.ARW"
        );
    }
}
