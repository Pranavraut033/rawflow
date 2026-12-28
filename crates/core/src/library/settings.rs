// SPDX-License-Identifier: GPL-3.0-or-later
//! UI and local settings (S09 §3.7): `ui_settings` (synced by S07 as `settings/ui.json`) and
//! `local_settings` (never synced or sent).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::Library;
use crate::edit::{EditError, Group};
use crate::export::{fill_name, valid_own_presets, validate_settings, ExportError, ExportSettings};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// S09 §3.7: the stored `value` stays under this many bytes.
const MAX_VALUE_BYTES: usize = 64 * 1024;
/// S07 §3.5: a stored or uploaded version vector holds at most this many entries.
const MAX_VV: usize = 64;
const KEYS: [&str; 11] = [
    "paste_groups",
    "show_paired_jpegs",
    "favourite_presets",
    "hidden_presets",
    "author_name",
    "export_settings",
    "theme",
    "learning_mode",
    "panel_layout",
    "show_backup",
    "import_style",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Theme {
    #[serde(rename = "system")]
    System,
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
    #[serde(rename = "high-contrast")]
    HighContrast,
}

/// How the Import page draws the copying (S15 §5.2); both draw the same import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ImportPageStyle {
    Cupboard,
    LightTable,
}

/// S10 §2.4. Ids are strings so an id this version does not know is kept.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PanelLayout {
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    pub promoted: Vec<String>,
    pub reset_gen: u32,
}

/// One synced setting with its typed value (S09 §3.7, §3.9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "key", content = "value", rename_all = "snake_case")]
pub enum Setting {
    PasteGroups(Vec<Group>),
    ShowPairedJpegs(bool),
    FavouritePresets(Vec<String>),
    HiddenPresets(Vec<String>),
    AuthorName(String),
    ExportSettings(ExportSettings),
    Theme(Theme),
    LearningMode(bool),
    PanelLayout(PanelLayout),
    /// Whether backing up and clearing the card are shown (S15 §5.2).
    ShowBackup(bool),
    ImportStyle(ImportPageStyle),
}

const CREATE: &str = "
CREATE TABLE IF NOT EXISTS ui_settings(
  id INTEGER PRIMARY KEY CHECK (id = 1), value TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 0,
  device TEXT NOT NULL DEFAULT '', vv TEXT NOT NULL DEFAULT '{}');
CREATE TABLE IF NOT EXISTS local_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);";

fn defaults() -> Map<String, Value> {
    let mut export = serde_json::to_value(ExportSettings::default()).unwrap_or(Value::Null);
    if let Some(o) = export.as_object_mut() {
        o.remove("dest");
    }
    let mut m = Map::new();
    m.insert("paste_groups".into(), json!(Group::PASTE_DEFAULT));
    m.insert("show_paired_jpegs".into(), json!(false));
    m.insert("favourite_presets".into(), json!([]));
    m.insert("hidden_presets".into(), json!([]));
    m.insert("author_name".into(), json!("Me"));
    m.insert("export_settings".into(), export);
    m.insert("theme".into(), json!("system"));
    m.insert("learning_mode".into(), json!(true));
    m.insert(
        "panel_layout".into(),
        json!({"pinned": [], "hidden": [], "promoted": [], "reset_gen": 0}),
    );
    m.insert("show_backup".into(), json!(false));
    m.insert("import_style".into(), json!("cupboard"));
    m
}

fn parse_obj(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// Create both tables and the default row when absent; an unreadable `value` goes back to the
/// defaults and its old text to the log (S09 §2 item 9).
pub(crate) fn ensure(c: &Connection) -> Result<(), EditError> {
    c.execute_batch(CREATE)?;
    let text = Value::Object(defaults()).to_string();
    c.execute(
        "INSERT OR IGNORE INTO ui_settings(id, value, rev, device, vv) VALUES(1, ?1, 0, '', '{}')",
        [&text],
    )?;
    let old: String = c.query_row("SELECT value FROM ui_settings WHERE id = 1", [], |r| {
        r.get(0)
    })?;
    if parse_obj(&old).is_none() {
        log::warn!(
            "ui_settings.value is unreadable and was replaced by the defaults; old text: {old}"
        );
        c.execute("UPDATE ui_settings SET value = ?1 WHERE id = 1", [&text])?;
    }
    // Settings nobody ever changed (`rev` 0) follow the default that leaves the location out; a saved choice stays.
    c.execute(
        "UPDATE ui_settings SET value = json_set(value, '$.export_settings.metadata', 'no_gps')
         WHERE id = 1 AND rev = 0 AND json_extract(value, '$.export_settings.metadata') = 'all'",
        [],
    )?;
    Ok(())
}

fn bad(name: &str, why: &str) -> ExportError {
    ExportError::Library(super::arg(name, why))
}

fn db(e: rusqlite::Error) -> ExportError {
    ExportError::Library(EditError::from(e))
}

fn id_list<'a>(name: &str, v: &'a Value, max: usize) -> Result<Vec<&'a str>, ExportError> {
    let a = v
        .as_array()
        .ok_or_else(|| bad(name, "must be a list of text"))?;
    if a.len() > max {
        return Err(bad(name, &format!("at most {max} entries")));
    }
    a.iter()
        .map(|x| {
            x.as_str()
                .ok_or_else(|| bad(name, "must be a list of text"))
        })
        .collect()
}

pub(crate) fn is_bidi(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Validate one synced key's value (S09 §3.7).
fn check(key: &str, v: &Value) -> Result<(), ExportError> {
    match key {
        "paste_groups" => {
            id_list(key, v, 11)?;
            serde_json::from_value::<Vec<Group>>(v.clone())
                .map_err(|_| bad(key, "not a group id"))?;
        }
        "favourite_presets" | "hidden_presets" => {
            id_list(key, v, 300)?;
        }
        "show_paired_jpegs" | "learning_mode" | "show_backup" => {
            if !v.is_boolean() {
                return Err(bad(key, "must be true or false"));
            }
        }
        "author_name" => {
            let s = v.as_str().ok_or_else(|| bad(key, "must be text"))?;
            let n = s.chars().count();
            if !(1..=80).contains(&n) {
                return Err(bad(key, "must be 1 to 80 characters"));
            }
            if s.chars().any(|c| c.is_control() || is_bidi(c)) {
                return Err(bad(key, "must not hold control or direction characters"));
            }
        }
        "export_settings" => {
            let mut v = v.clone();
            v.as_object_mut()
                .ok_or_else(|| bad(key, "must be an object"))?
                .remove("dest");
            let s: ExportSettings = serde_json::from_value(v)
                .map_err(|_| bad(key, "not a valid export settings object"))?;
            validate_settings(&s)?;
            fill_name(&s.name, "IMG_0001", 1, "2026-01-01", "preset")?;
        }
        "theme" => {
            if !v
                .as_str()
                .is_some_and(|t| ["system", "light", "dark", "high-contrast"].contains(&t))
            {
                return Err(bad(key, "not a theme"));
            }
        }
        "import_style" => {
            serde_json::from_value::<ImportPageStyle>(v.clone())
                .map_err(|_| bad(key, "not an import style"))?;
        }
        "panel_layout" => {
            let p: PanelLayout = serde_json::from_value(v.clone())
                .map_err(|_| bad(key, "not a valid panel layout"))?;
            if [&p.pinned, &p.hidden, &p.promoted]
                .iter()
                .any(|l| l.len() > 200)
            {
                return Err(bad(key, "at most 200 entries per list"));
            }
        }
        _ => return Err(bad(key, "unknown setting")),
    }
    Ok(())
}

struct Row {
    value: String,
    rev: u64,
    device: String,
    vv: BTreeMap<String, u64>,
}

fn read_row(c: &Connection) -> rusqlite::Result<Row> {
    c.query_row(
        "SELECT value, rev, device, vv FROM ui_settings WHERE id = 1",
        [],
        |r| {
            let vv: String = r.get(3)?;
            Ok(Row {
                value: r.get(0)?,
                rev: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                device: r.get(2)?,
                vv: serde_json::from_str(&vv).unwrap_or_default(),
            })
        },
    )
}

/// S07 §3.5: while more than 64 entries, drop the smallest value (ties: the smaller device id),
/// never the `keep` entry.
fn cap(vv: &mut BTreeMap<String, u64>, keep: &str) {
    while vv.len() > MAX_VV {
        let Some(k) = vv
            .iter()
            .filter(|(k, _)| k.as_str() != keep)
            .min_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)))
            .map(|(k, _)| k.clone())
        else {
            return;
        };
        vv.remove(&k);
    }
}

fn write_vv_row(
    c: &Connection,
    value: &str,
    rev: u64,
    device: &str,
    vv: &BTreeMap<String, u64>,
) -> Result<(), ExportError> {
    c.execute(
        "UPDATE ui_settings SET value = ?1, rev = ?2, device = ?3, vv = ?4 WHERE id = 1",
        params![
            value,
            i64::try_from(rev).unwrap_or(i64::MAX),
            device,
            serde_json::to_string(vv).unwrap_or_else(|_| "{}".into())
        ],
    )
    .map_err(db)?;
    Ok(())
}

fn set_inner(
    c: &mut Connection,
    device: &str,
    key: &str,
    new: Value,
) -> Result<Vec<String>, ExportError> {
    let tx = super::write_tx(c)?;
    let row = read_row(&tx).map_err(db)?;
    let mut obj = parse_obj(&row.value).unwrap_or_else(defaults);
    let current = obj.get(key).cloned().or_else(|| defaults().remove(key));
    if current.as_ref() == Some(&new) {
        return Ok(Vec::new());
    }
    obj.insert(key.to_string(), new);
    let text = Value::Object(obj).to_string();
    if text.len() > MAX_VALUE_BYTES {
        return Err(bad(key, "the settings would be too large"));
    }
    let rev = row.rev + 1;
    let mut vv = row.vv;
    vv.insert(device.to_string(), rev);
    cap(&mut vv, device);
    write_vv_row(&tx, &text, rev, device, &vv)?;
    tx.commit().map_err(db)?;
    Ok(vec![key.to_string()])
}

fn remote_inner(
    c: &mut Connection,
    value: &Value,
    rev: u64,
    device: &str,
    vv: &BTreeMap<String, u64>,
) -> Result<bool, ExportError> {
    if i64::try_from(rev).is_err() {
        return Err(bad("rev", "too large"));
    }
    let hex32 =
        |s: &str| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if vv.len() > MAX_VV || vv.iter().any(|(k, n)| !hex32(k) || *n < 1) {
        return Err(bad(
            "vv",
            "at most 64 entries, device ids of 32 hex digits, values from 1",
        ));
    }
    if !hex32(device) {
        return Err(bad("device", "must be 32 hex digits"));
    }
    let obj = value
        .as_object()
        .ok_or_else(|| bad("settings", "must be an object"))?;
    for (k, v) in obj {
        if KEYS.contains(&k.as_str()) {
            check(k, v)?;
        }
    }
    let text = value.to_string();
    if text.len() > MAX_VALUE_BYTES {
        return Err(bad("settings", "the settings are too large"));
    }
    let tx = super::write_tx(c)?;
    let row = read_row(&tx).map_err(db)?;
    // S07 `pick`: the higher `(rev, device)`; equal pairs with different content: the higher BLAKE3
    // of the canonical JSON (object keys are sorted).
    let digest = |text: &str| {
        let canon = serde_json::from_str::<Value>(text)
            .map_or_else(|_| text.to_string(), |v| v.to_string());
        *blake3::hash(canon.as_bytes()).as_bytes()
    };
    let wins = match (rev, device).cmp(&(row.rev, row.device.as_str())) {
        std::cmp::Ordering::Equal => digest(&text) > digest(&row.value),
        o => o.is_gt(),
    };
    let mut merged = row.vv.clone();
    for (k, n) in vv {
        let e = merged.entry(k.clone()).or_insert(0);
        *e = (*e).max(*n);
    }
    let (value, rev, device) = if wins {
        (text, rev, device.to_string())
    } else {
        (row.value, row.rev, row.device)
    };
    cap(&mut merged, &device);
    write_vv_row(&tx, &value, rev, &device, &merged)?;
    tx.commit().map_err(db)?;
    Ok(wins)
}

const LOCAL_KEYS: [&str; 17] = [
    "control_usage",
    "control_usage_gen",
    "tips_dismissed",
    "export_dest",
    "import_root",
    "backup_dest",
    "backup_dest_exports",
    "google_photos",
    "card_run",
    "window",
    "last_folder",
    "closeups_open",
    "loupe_on",
    "prefer_offer_done",
    "clipboard",
    "export_presets",
    "export_preset",
];

/// S09 §3.7 local keys.
fn check_local(key: &str, v: &Value) -> Result<(), EditError> {
    let ok = match key {
        "control_usage" => v
            .as_object()
            .is_some_and(|o| o.values().all(|n| n.as_u64().is_some())),
        "control_usage_gen" => v.as_u64().is_some(),
        "tips_dismissed" => v
            .as_array()
            .is_some_and(|a| a.len() <= 100 && a.iter().all(Value::is_string)),
        "export_dest" | "import_root" => v
            .as_str()
            .is_some_and(|s| std::path::Path::new(s).is_absolute()),
        "backup_dest" | "backup_dest_exports" => v.as_object().is_some_and(|o| {
            let value = o.get("value").and_then(Value::as_str).unwrap_or("");
            o.len() == 2
                && !value.is_empty()
                && match o.get("kind").and_then(Value::as_str) {
                    Some("local") => std::path::Path::new(value).is_absolute(),
                    Some("remote") => true,
                    _ => false,
                }
        }),
        // The account exports are added to an album of; null: off.
        "google_photos" => v.is_null() || v.as_str().is_some_and(|s| !s.is_empty()),
        // null: no run. Otherwise the card folder, its trips and the finished steps.
        "card_run" => {
            v.is_null()
                || v.as_object().is_some_and(|o| {
                    let steps = ["import", "cull", "backup", "free"];
                    o.len() == 3
                        && o.get("src")
                            .and_then(Value::as_str)
                            .is_some_and(|s| std::path::Path::new(s).is_absolute())
                        && o.get("trips").and_then(Value::as_array).is_some_and(|a| {
                            a.len() <= 100
                                && a.iter().all(|t| {
                                    t.as_object().is_some_and(|t| {
                                        t.len() == 2
                                            && t.get("name")
                                                .and_then(Value::as_str)
                                                .is_some_and(|n| !n.is_empty())
                                            && t.get("folder").is_some_and(Value::is_u64)
                                    })
                                })
                        })
                        && o.get("finished")
                            .and_then(Value::as_array)
                            .is_some_and(|a| {
                                a.iter()
                                    .all(|s| s.as_str().is_some_and(|s| steps.contains(&s)))
                                    && a.iter()
                                        .enumerate()
                                        .all(|(i, s)| !a.iter().take(i).any(|p| p == s))
                            })
                })
        }
        "window" => v.as_object().is_some_and(|o| {
            o.len() == 4
                && ["x", "y", "w", "h"]
                    .iter()
                    .all(|k| o.get(*k).is_some_and(|n| n.is_i64() || n.is_u64()))
        }),
        "last_folder" => v.as_i64().is_some(),
        "closeups_open" | "loupe_on" | "prefer_offer_done" => v.is_boolean(),
        "clipboard" => serde_json::from_value::<Vec<super::ClipboardEntry>>(v.clone())
            .is_ok_and(|list| super::clipboard::validate_entries(&list)),
        "export_presets" => {
            serde_json::from_value(v.clone()).is_ok_and(|own: Vec<_>| valid_own_presets(&own))
        }
        // The name of the export preset used last; null: none.
        "export_preset" => v.is_null() || v.is_string(),
        _ => return Err(super::arg(key, "unknown setting")),
    };
    if ok {
        Ok(())
    } else {
        Err(super::arg(key, "wrong type or out of range"))
    }
}

impl Setting {
    /// An untyped `{key, value}` (S09 §3.1 `settings_set`): an unknown key or a wrong JSON type is
    /// `E_ARG`. Limits are checked by `set_setting`.
    pub fn from_json(key: &str, value: Value) -> Result<Setting, ExportError> {
        if !KEYS.contains(&key) {
            return Err(bad(key, "unknown setting"));
        }
        serde_json::from_value(json!({ "key": key, "value": value }))
            .map_err(|_| bad(key, "wrong type"))
    }
}

impl Library {
    /// The synced settings: stored values over the defaults; unknown stored keys are not returned.
    pub fn settings(&self) -> Result<Value, EditError> {
        let row = self.with(|c| Ok(read_row(c)?))?;
        let stored = parse_obj(&row.value).unwrap_or_default();
        let mut out = defaults();
        for k in KEYS {
            if let Some(v) = stored.get(k).filter(|v| check(k, v).is_ok()) {
                out.insert(k.to_string(), v.clone());
            }
        }
        Ok(Value::Object(out))
    }

    /// Validate and store one setting in one transaction. Returns the keys whose value changed
    /// (empty, nothing written, when the value is already the current one).
    pub fn set_setting(&self, setting: Setting) -> Result<Vec<String>, ExportError> {
        let mut v = serde_json::to_value(&setting).map_err(|_| bad("setting", "not a setting"))?;
        let key = v
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut new = v.get_mut("value").map(Value::take).unwrap_or(Value::Null);
        if let Some(o) = new.as_object_mut().filter(|_| key == "export_settings") {
            o.remove("dest");
        }
        check(&key, &new)?;
        let device = self.device().to_string();
        self.with(|c| Ok(set_inner(c, &device, &key, new)))?
    }

    /// S07's merge result for the settings group: `true` when `(rev, device)` won and the value
    /// was replaced; `vv` is stored as the entry-wise maximum either way.
    pub fn apply_remote_settings(
        &self,
        value: &Value,
        rev: u64,
        device: &str,
        vv: &BTreeMap<String, u64>,
    ) -> Result<bool, ExportError> {
        self.with(|c| Ok(remote_inner(c, value, rev, device, vv)))?
    }

    /// One local setting; `None` when unset.
    pub fn local_setting(&self, key: &str) -> Result<Option<Value>, EditError> {
        if !LOCAL_KEYS.contains(&key) {
            return Err(super::arg(key, "unknown setting"));
        }
        let text: Option<String> = self.with(|c| {
            Ok(c.query_row(
                "SELECT value FROM local_settings WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()?)
        })?;
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
    }

    pub fn set_local_setting(&self, key: &str, value: &Value) -> Result<(), EditError> {
        check_local(key, value)?;
        let text = value.to_string();
        self.with(|c| {
            c.execute(
                "INSERT INTO local_settings(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, text],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod local_tests {
    use super::*;

    #[test]
    fn closeups_open_and_loupe_on_round_trip() {
        let root = std::env::temp_dir().join(format!("rawflow-local-keys-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        for key in ["closeups_open", "loupe_on", "prefer_offer_done"] {
            assert_eq!(lib.local_setting(key).unwrap(), None);
            lib.set_local_setting(key, &json!(true)).unwrap();
            assert_eq!(lib.local_setting(key).unwrap(), Some(json!(true)));
            lib.set_local_setting(key, &json!(false)).unwrap();
            assert_eq!(lib.local_setting(key).unwrap(), Some(json!(false)));
            assert!(lib.set_local_setting(key, &json!(1)).is_err());
        }
    }

    #[test]
    fn backup_dest_validates() {
        let ok = |v| {
            let r = check_local("backup_dest", &v).is_ok();
            assert_eq!(check_local("backup_dest_exports", &v).is_ok(), r);
            r
        };
        assert!(ok(json!({"kind": "local", "value": "/Volumes/Backup"})));
        assert!(ok(json!({"kind": "remote", "value": "nas:photos"})));
        assert!(!ok(json!({"kind": "local", "value": "Backup/rel"})));
        assert!(!ok(json!({"kind": "cloud", "value": "/x"})));
        assert!(!ok(json!({"kind": "remote", "value": ""})));
    }

    #[test]
    fn card_run_validates() {
        let ok = |v| check_local("card_run", &v).is_ok();
        let trips = json!([{"name": "Lisbon", "folder": 3}]);
        let run = |src, finished| json!({"src": src, "trips": trips, "finished": finished});
        assert!(ok(run("/Volumes/EOS", json!(["import", "cull"]))));
        assert!(ok(json!(null)));
        assert!(!ok(run("EOS/rel", json!([]))));
        assert!(!ok(run("/Volumes/EOS", json!(["import", "print"]))));
        assert!(!ok(run("/Volumes/EOS", json!(["import", "import"]))));
        assert!(!ok(json!({"src": "/Volumes/EOS", "finished": []})));
        assert!(!ok(
            json!({"src": "/Volumes/EOS", "trips": [], "finished": [], "extra": 1})
        ));
    }
}
