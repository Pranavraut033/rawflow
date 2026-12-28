// SPDX-License-Identifier: GPL-3.0-or-later
//! S09 §3.7 settings store, core halves (no events here): refusals, defaults on open, remote apply.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::edit::Group;
use rawflow_core::export::ExportSettings;
use rawflow_core::library::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, Once};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-settings-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    temp::remove_at_end(&p);
    p.canonicalize().unwrap()
}

fn open(root: &std::path::Path) -> Library {
    Library::open_in(&root.join("data"), &root.join("cache")).unwrap()
}

fn raw(root: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(root.join("data").join("library.db")).unwrap()
}

type Stored = (String, i64, String, BTreeMap<String, u64>);

fn stored(root: &std::path::Path) -> Stored {
    let (value, rev, device, vv): (String, i64, String, String) = raw(root)
        .query_row(
            "SELECT value, rev, device, vv FROM ui_settings WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    (value, rev, device, serde_json::from_str(&vv).unwrap())
}

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        LOG.lock().unwrap().push(r.args().to_string());
    }
    fn flush(&self) {}
}

fn capture_log() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&Capture).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
    });
}

/// A 32-hex device id made of one digit.
fn dev(c: char) -> String {
    c.to_string().repeat(32)
}

fn code(e: &rawflow_core::export::ExportError) -> &'static str {
    e.code()
}

#[test]
fn s09_a23_refusals_write_nothing_and_a_change_raises_rev() {
    let root = tmp("a23");
    let lib = open(&root);
    let before = stored(&root);
    let twelve = vec![Group::Preset; 12];
    let refused: Vec<(&str, Setting)> = vec![
        ("paste_groups 12", Setting::PasteGroups(twelve)),
        (
            "301 favourites",
            Setting::FavouritePresets(vec!["a".into(); 301]),
        ),
        ("301 hidden", Setting::HiddenPresets(vec!["a".into(); 301])),
        // 300 entries of 250 bytes: within the count, over 64 KiB in total.
        (
            "over 64 KiB",
            Setting::FavouritePresets(vec!["a".repeat(250); 300]),
        ),
        ("author empty", Setting::AuthorName(String::new())),
        ("author 81", Setting::AuthorName("a".repeat(81))),
        ("author U+202E", Setting::AuthorName("a\u{202E}b".into())),
        // `PanelLayout` is not re-exported from `library`, so the value is built through serde.
        (
            "panel_layout 201",
            serde_json::from_value(json!({"key": "panel_layout", "value": {
                "pinned": vec!["x"; 201], "hidden": [], "promoted": [], "reset_gen": 0}}))
            .unwrap(),
        ),
    ];
    for (what, s) in refused {
        let e = lib.set_setting(s).unwrap_err();
        assert_eq!(code(&e), "E_ARG", "{what}");
    }
    // Untyped input, as the app command passes it: refused by `from_json`.
    for (what, key, v) in [
        ("unknown key", "zzz", json!(1)),
        ("wrong type", "show_paired_jpegs", json!("yes")),
        ("unknown group", "paste_groups", json!(["bogus"])),
        ("theme", "theme", json!("neon")),
    ] {
        let e = Setting::from_json(key, v).unwrap_err();
        assert_eq!(code(&e), "E_ARG", "{what}");
    }
    let ok = Setting::from_json("show_paired_jpegs", json!(true)).unwrap();
    assert_eq!(ok, Setting::ShowPairedJpegs(true));
    // Limits are checked by `set_setting`, also for untyped input.
    let many = Setting::from_json("favourite_presets", json!(vec!["a"; 301])).unwrap();
    assert_eq!(code(&lib.set_setting(many).unwrap_err()), "E_ARG");
    // The same wrong type arriving from a remote device is `E_ARG` too.
    let remote = |v: Value| lib.apply_remote_settings(&v, 9, &dev('f'), &BTreeMap::new());
    assert_eq!(
        code(&remote(json!({"show_paired_jpegs": "yes"})).unwrap_err()),
        "E_ARG"
    );
    let q0 = ExportSettings {
        quality: 0,
        ..Default::default()
    };
    let e = lib.set_setting(Setting::ExportSettings(q0)).unwrap_err();
    assert_eq!(code(&e), "E_EXPORT_SETTING");
    let bad_name = ExportSettings {
        name: "a/b".into(),
        ..Default::default()
    };
    let e = lib
        .set_setting(Setting::ExportSettings(bad_name))
        .unwrap_err();
    assert_eq!(code(&e), "E_EXPORT_NAME");
    // Remote refusals, before any write.
    let r = |rev: u64, d: &str, vv: &BTreeMap<String, u64>| {
        lib.apply_remote_settings(&json!({}), rev, d, vv)
    };
    let big: BTreeMap<String, u64> = (0..65).map(|i| (format!("{i:032x}"), 1)).collect();
    let zero: BTreeMap<String, u64> = [(dev('a'), 0)].into();
    let short: BTreeMap<String, u64> = [("aa".to_string(), 1)].into();
    for (what, res) in [
        ("rev over i64", r(u64::MAX, &dev('a'), &BTreeMap::new())),
        ("device not hex", r(1, "bb", &BTreeMap::new())),
        ("65 entries", r(1, &dev('a'), &big)),
        ("value 0", r(1, &dev('a'), &zero)),
        ("vv key not hex", r(1, &dev('a'), &short)),
    ] {
        assert_eq!(code(&res.unwrap_err()), "E_ARG", "{what}");
    }
    let e = lib.set_local_setting("window", &json!(5)).unwrap_err();
    assert_eq!(e.code(), "E_ARG");
    assert_eq!(
        lib.set_local_setting("zzz", &json!(1)).unwrap_err().code(),
        "E_ARG"
    );
    assert_eq!(lib.local_setting("window").unwrap(), None);
    assert_eq!(stored(&root), before, "a refusal writes nothing");

    let changed = lib.set_setting(Setting::AuthorName("Ana".into())).unwrap();
    assert_eq!(changed, vec!["author_name".to_string()]);
    let (_, rev, device, vv) = stored(&root);
    assert_eq!(rev, before.1 + 1);
    assert_eq!(device, lib.device_id());
    assert_eq!(vv.get(lib.device_id()), Some(&(rev as u64)));
    assert_eq!(lib.settings().unwrap()["author_name"], "Ana");
    // The same value again changes nothing.
    assert!(lib
        .set_setting(Setting::AuthorName("Ana".into()))
        .unwrap()
        .is_empty());
    assert_eq!(stored(&root).1, rev);
}

#[test]
fn s09_a44_tables_and_defaults_are_created_on_open() {
    let root = tmp("a44");
    drop(open(&root));
    {
        let c = raw(&root);
        c.execute_batch("DROP TABLE ui_settings; DROP TABLE local_settings;")
            .unwrap();
    }
    let lib = open(&root);
    let s = lib.settings().unwrap();
    assert_eq!(s["theme"], "system");
    assert_eq!(s["learning_mode"], true);
    assert_eq!(s["show_paired_jpegs"], false);
    assert_eq!(s["author_name"], "Me");
    assert_eq!(s["favourite_presets"], json!([]));
    assert_eq!(s["hidden_presets"], json!([]));
    assert_eq!(
        s["paste_groups"],
        json!(["preset", "light", "wb", "colour", "detail", "effects"])
    );
    assert_eq!(
        s["panel_layout"],
        json!({"pinned": [], "hidden": [], "promoted": [], "reset_gen": 0})
    );
    assert_eq!(s["export_settings"]["quality"], 90);
    assert_eq!(s["export_settings"]["metadata"], "no_gps");
    assert!(s["export_settings"].get("dest").is_none());
    assert_eq!(lib.local_setting("window").unwrap(), None);
    lib.set_local_setting("window", &json!({"x": -5, "y": 0, "w": 1200, "h": 800}))
        .unwrap();
    lib.set_local_setting("control_usage", &json!({"basic.exposure_ev": 3}))
        .unwrap();
    assert_eq!(
        lib.local_setting("window").unwrap(),
        Some(json!({"x": -5, "y": 0, "w": 1200, "h": 800}))
    );
    assert!(lib.settings().unwrap().get("window").is_none());
    assert!(lib.settings().unwrap().get("control_usage").is_none());
    let version: String = raw(&root)
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "1");
    // A stored known key that fails its check falls back to its default.
    raw(&root)
        .execute(
            "UPDATE ui_settings SET value = '{\"theme\":5,\"author_name\":\"Zed\"}'",
            [],
        )
        .unwrap();
    let s = lib.settings().unwrap();
    assert_eq!(s["theme"], "system");
    assert_eq!(s["author_name"], "Zed");
    assert_eq!(s["learning_mode"], true);
}

#[test]
fn s09_a45_unreadable_value_resets_and_remote_applies_by_pick() {
    capture_log();
    let root = tmp("a45");
    drop(open(&root));
    raw(&root)
        .execute("UPDATE ui_settings SET value = 'not json-unique-a45'", [])
        .unwrap();
    let lib = open(&root);
    assert!(LOG
        .lock()
        .unwrap()
        .iter()
        .any(|l| l.contains("not json-unique-a45")));
    assert_eq!(lib.settings().unwrap()["theme"], "system");

    let vv = |pairs: &[(char, u64)]| -> BTreeMap<String, u64> {
        pairs.iter().map(|(k, n)| (dev(*k), *n)).collect()
    };
    let (a, b, c, f) = (dev('a'), dev('b'), dev('c'), dev('f'));
    let won = lib
        .apply_remote_settings(&json!({"theme": "dark", "zzz": 1}), 3, &b, &vv(&[('b', 3)]))
        .unwrap();
    assert!(won);
    let s = lib.settings().unwrap();
    assert_eq!(s["theme"], "dark");
    assert!(s.get("zzz").is_none());
    let (value, rev, device, merged) = stored(&root);
    assert!(value.contains("\"zzz\":1"));
    assert_eq!((rev, device.as_str()), (3, b.as_str()));
    assert_eq!(merged, vv(&[('b', 3)]));

    // A lower pair, and an equal rev with a lower device, lose; `vv` is the entry-wise maximum.
    let lost = lib
        .apply_remote_settings(
            &json!({"theme": "light"}),
            2,
            &f,
            &vv(&[('f', 2), ('b', 1)]),
        )
        .unwrap();
    assert!(!lost);
    let lost = lib
        .apply_remote_settings(&json!({"theme": "light"}), 3, &a, &vv(&[('a', 3)]))
        .unwrap();
    assert!(!lost);
    let (value2, rev2, device2, merged2) = stored(&root);
    assert_eq!((value2, rev2, device2.as_str()), (value, 3, b.as_str()));
    assert_eq!(merged2, vv(&[('a', 3), ('b', 3), ('f', 2)]));
    assert_eq!(lib.settings().unwrap()["theme"], "dark");

    // The same pair and content again changes nothing; a higher device at the same rev wins.
    assert!(!lib
        .apply_remote_settings(&json!({"theme": "dark", "zzz": 1}), 3, &b, &vv(&[('b', 3)]))
        .unwrap());
    assert!(lib
        .apply_remote_settings(&json!({"theme": "light"}), 3, &c, &vv(&[('c', 3)]))
        .unwrap());
    assert_eq!(lib.settings().unwrap()["theme"], "light");
}

/// S07 `pick`: equal `(rev, device)` with different content: the higher BLAKE3 of the canonical
/// JSON wins, whatever the order of arrival.
#[test]
fn s09_a45_equal_pair_is_decided_by_content_hash() {
    let (x, y) = (json!({"theme": "dark"}), json!({"theme": "light"}));
    let hash = |v: &Value| blake3::hash(v.to_string().as_bytes());
    let want = if hash(&x).as_bytes() > hash(&y).as_bytes() {
        "dark"
    } else {
        "light"
    };
    let vv: BTreeMap<String, u64> = [(dev('d'), 5)].into();
    for (first, second) in [(&x, &y), (&y, &x)] {
        let root = tmp("a45-tie");
        let lib = open(&root);
        assert!(lib.apply_remote_settings(first, 5, &dev('d'), &vv).unwrap());
        lib.apply_remote_settings(second, 5, &dev('d'), &vv)
            .unwrap();
        assert_eq!(lib.settings().unwrap()["theme"], want);
    }
}

#[test]
fn s09_a45_vv_is_capped_at_64_keeping_the_winner_and_the_largest() {
    let root = tmp("a45-cap");
    let lib = open(&root);
    let id = |i: u64| format!("{i:032x}");
    let winner = dev('f');
    let first: BTreeMap<String, u64> = (0..40).map(|i| (id(i), 1 + i)).collect();
    assert!(lib
        .apply_remote_settings(&json!({}), 50, &winner, &first)
        .unwrap());
    let mut second: BTreeMap<String, u64> = (100..139).map(|i| (id(i), 1 + i)).collect();
    second.insert(winner.clone(), 60);
    assert!(lib
        .apply_remote_settings(&json!({}), 60, &winner, &second)
        .unwrap());
    let (_, _, _, capped) = stored(&root);
    // 80 entries: the 16 smallest values (ids 0..16) go; the winner's entry stays.
    let mut want: Vec<String> = (16..40).chain(100..139).map(id).collect();
    want.push(winner);
    want.sort();
    assert_eq!(capped.keys().cloned().collect::<Vec<_>>(), want);
}

/// S10-A22: the child ids of the composites count for their control; `strength` and unknown ids for none.
#[test]
fn s10_a22_child_ids_count_for_their_control() {
    let root = tmp("panel-run-children");
    let lib = open(&root);
    let ids: Vec<String> = [
        "basic.hsl.red.h",
        "basic.hsl.blue.s",
        "basic.split_tone.balance",
        "basic.wb_pick",
        "strength",
        "nope",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut run = PanelRun::default();
    run.used(&lib, &ids).unwrap();
    assert_eq!(
        lib.local_setting("control_usage").unwrap(),
        Some(json!({"basic.hsl": 1, "basic.split_tone": 1, "wb_picker": 1}))
    );
}

/// S10 §2.4 run: counts go up once per run, promotion at the next start with its notice once, a
/// reset elsewhere zeroes counts, and Undo of a reset puts the layout and counts back.
#[test]
fn s10_a22_panel_run() {
    let root = tmp("panel-run");
    let lib = open(&root);
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let layout = |lib: &Library| -> PanelLayout {
        serde_json::from_value(lib.settings().unwrap()["panel_layout"].clone()).unwrap()
    };
    // Three runs that each touch Whites twice: one count per run.
    for _ in 0..3 {
        let mut run = PanelRun::default();
        let (st, _) = run.state(&lib).unwrap();
        assert_eq!(st.notice, None);
        run.used(&lib, &ids(&["basic.whites", "basic.whites", "nope"]))
            .unwrap();
        run.used(&lib, &ids(&["basic.whites"])).unwrap();
    }
    assert_eq!(
        lib.local_setting("control_usage").unwrap(),
        Some(json!({"basic.whites": 3}))
    );

    let mut run = PanelRun::default();
    let (st, keys) = run.state(&lib).unwrap();
    assert_eq!(keys, ["panel_layout"]);
    assert_eq!(
        st.notice.as_deref(),
        Some("Added Whites to the panel because you use it often.")
    );
    assert!(st.sections[0].front.contains(&"basic.whites".to_string()));
    assert_eq!(
        run.state(&lib).unwrap().0.notice,
        None,
        "the notice is handed out once"
    );
    assert_eq!(layout(&lib).promoted, ids(&["basic.whites"]));

    // Reset, then Undo: the stored layout and this device's counts come back.
    let (st, _) = run.change(&lib, PanelChange::ResetLayout, "").unwrap();
    assert_eq!(
        st.notice.as_deref(),
        Some("The panel is back to its default layout.")
    );
    assert_eq!(layout(&lib).reset_gen, 1);
    assert_eq!(lib.local_setting("control_usage").unwrap(), Some(json!({})));
    let (st, _) = run.change(&lib, PanelChange::Undo, "").unwrap();
    assert!(st.sections[0].front.contains(&"basic.whites".to_string()));
    assert_eq!(layout(&lib).reset_gen, 0);
    assert_eq!(
        lib.local_setting("control_usage").unwrap(),
        Some(json!({"basic.whites": 3}))
    );

    // A reset on another device (a higher reset_gen) zeroes the counts at the next start.
    lib.set_setting(Setting::PanelLayout(PanelLayout {
        reset_gen: 4,
        ..PanelLayout::default()
    }))
    .unwrap();
    PanelRun::default().state(&lib).unwrap();
    assert_eq!(lib.local_setting("control_usage").unwrap(), Some(json!({})));
    assert_eq!(
        lib.local_setting("control_usage_gen").unwrap(),
        Some(json!(4))
    );

    // Pin goes to the fresh stored copy, so a remote addition survives (S10-A45).
    let mut run = PanelRun::default();
    run.state(&lib).unwrap();
    lib.set_setting(Setting::PanelLayout(PanelLayout {
        pinned: ids(&["remote.id"]),
        reset_gen: 4,
        ..PanelLayout::default()
    }))
    .unwrap();
    let (st, _) = run.change(&lib, PanelChange::Pin, "basic.hsl").unwrap();
    assert_eq!(layout(&lib).pinned, ids(&["remote.id", "basic.hsl"]));
    assert_eq!(st.sections[2].id, "colour");
    assert_eq!(
        st.sections[2].front,
        ids(&["basic.vibrance", "basic.saturation", "basic.hsl"])
    );
}

/// S10-A24/A26 undo of a promotion hides the control for good; A46 the notice survives a first
/// `used` call; A28 Undo of Show everything restores the lists; A29 a reset writes the new
/// generation; A31 a remote change mid-run does not move the shown layout.
#[test]
fn s10_a24_panel_run_undo_and_notice() {
    let root = tmp("panel-run-undo");
    let lib = open(&root);
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let layout = |lib: &Library| -> PanelLayout {
        serde_json::from_value(lib.settings().unwrap()["panel_layout"].clone()).unwrap()
    };
    lib.set_local_setting("control_usage", &json!({"basic.blacks": 3}))
        .unwrap();

    let mut run = PanelRun::default();
    assert_eq!(run.used(&lib, &[]).unwrap(), ["panel_layout"]);
    let (st, _) = run.state(&lib).unwrap();
    assert_eq!(
        st.notice.as_deref(),
        Some("Added Blacks to the panel because you use it often."),
        "a first `used` call keeps the notice for the panel"
    );
    run.change(&lib, PanelChange::Undo, "").unwrap();
    assert_eq!(layout(&lib).hidden, ids(&["basic.blacks"]));
    let (st, keys) = PanelRun::default().state(&lib).unwrap();
    assert_eq!((st.notice, keys.len()), (None, 0), "never promoted again");

    // A31: another device's change mid-run leaves this run's layout alone.
    let mut run = PanelRun::default();
    let (before, _) = run.state(&lib).unwrap();
    lib.set_setting(Setting::PanelLayout(PanelLayout {
        pinned: ids(&["basic.skew"]),
        ..layout(&lib)
    }))
    .unwrap();
    assert_eq!(run.state(&lib).unwrap().0.sections, before.sections);

    // A28: Show everything, then Undo: the stored lists come back as they were.
    let stored = layout(&lib);
    let (st, _) = run.change(&lib, PanelChange::ShowEverything, "").unwrap();
    assert_eq!(
        st.notice.as_deref(),
        Some("Every control is now in the panel.")
    );
    assert!(st.sections.iter().all(|s| s.more.is_empty()));
    run.change(&lib, PanelChange::Undo, "").unwrap();
    assert_eq!(layout(&lib), stored);

    // A29: Reset layout writes the new generation in the same step.
    run.change(&lib, PanelChange::ResetLayout, "").unwrap();
    assert_eq!(layout(&lib).reset_gen, stored.reset_gen + 1);
    assert_eq!(
        lib.local_setting("control_usage_gen").unwrap(),
        Some(json!(stored.reset_gen + 1))
    );
    assert!(
        run.change(&lib, PanelChange::Unpin, "").is_err(),
        "unpin needs a control"
    );
}

#[test]
fn s15_backup_is_hidden_and_import_is_the_cupboard_until_chosen() {
    let root = tmp("s15");
    let lib = open(&root);
    // a library from before the two settings
    raw(&root)
        .execute("UPDATE ui_settings SET value = '{\"theme\":\"dark\"}'", [])
        .unwrap();
    let s = lib.settings().unwrap();
    assert_eq!(
        (&s["show_backup"], &s["theme"]),
        (&json!(false), &json!("dark"))
    );
    assert_eq!(s["import_style"], "cupboard");
    for (key, bad, good) in [
        ("show_backup", json!("yes"), json!(true)),
        ("import_style", json!("list"), json!("light_table")),
    ] {
        assert!(Setting::from_json(key, bad).is_err());
        let set = Setting::from_json(key, good.clone()).unwrap();
        assert_eq!(lib.set_setting(set).unwrap(), [key]);
        assert_eq!(lib.settings().unwrap()[key], good);
    }
    assert_eq!(
        stored(&root).0,
        r#"{"import_style":"light_table","show_backup":true,"theme":"dark"}"#
    );
}

/// Exports leave the location out unless a person kept it: untouched settings follow, a saved choice stays.
#[test]
fn s15_location_is_left_out_unless_it_was_kept() {
    let root = tmp("s15-location");
    drop(open(&root));
    let kept_at = |rev: i64| {
        raw(&root)
            .execute(
                "UPDATE ui_settings SET rev = ?1, value = json_set(value, '$.export_settings.metadata', 'all')",
                [rev],
            )
            .unwrap();
        open(&root).settings().unwrap()["export_settings"]["metadata"].clone()
    };
    assert_eq!(kept_at(0), "no_gps");
    assert_eq!(kept_at(1), "all");
}
