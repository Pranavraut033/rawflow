// SPDX-License-Identifier: GPL-3.0-or-later
//! Kill cases of S06 (S11 §3.4): `install.after_cube` (A14), `delete.after_tombstone` (A58) and
//! `delete.after_json`, and the lost-race case of A81. Each kill case re-runs itself as a child that aborts at the point (`common::kill_rerun`), then the
//! parent looks at what the child left and opens the library. Layout: `<dir>/data/library/` is the
//! library, `<dir>/data/presets/` the user presets.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::failpoint;
use rawflow_core::library::Library;
use rawflow_core::preset::{self, InstallOutcome, Preset, PresetState};
use rawflow_core::presets;
use serde_json::json;
use std::path::{Path, PathBuf};

/// One test at a time sets the data dir.
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn point_at(dir: &Path) {
    std::env::set_var("RAWFLOW_DATA_DIR", dir.join("data"));
    std::env::set_var("RAWFLOW_CACHE_DIR", dir.join("cache"));
    presets::invalidate();
}

fn open(dir: &Path) -> Library {
    Library::open_in(&dir.join("data/library"), &dir.join("cache")).unwrap()
}

fn with_lut(id: &str) -> Preset {
    preset::parse(
        &json!({
            "schema": 2, "id": id, "name": format!("Killed {id}"), "version": "1.0.0",
            "look": { "ops": [{ "basic": { "contrast": 20 } }] },
            "lut": { "file": "x.cube", "input_space": "srgb_display", "strength": 0.5 },
            "attribution": { "authors": [{ "name": "Tester" }] }
        })
        .to_string(),
    )
    .unwrap()
}

fn cube() -> Vec<u8> {
    rawflow_core::lut::Lut::identity(2).to_cube().into_bytes()
}

fn json_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("data/presets/{id}.json"))
}

fn lut_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("data/presets/luts/{id}.cube"))
}

#[test]
fn s06_a14_a_kill_after_the_lut_leaves_no_listed_preset_and_install_succeeds_again() {
    let _g = ENV.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(dir) = common::kill_child() {
        point_at(&dir);
        let lib = open(&dir);
        let _ = preset::install(&lib, with_lut("killed-a14"), Some(cube()));
        return;
    }
    let dir = common::kill_rerun(
        "s06_a14_a_kill_after_the_lut_leaves_no_listed_preset_and_install_succeeds_again",
        "install.after_cube",
    );
    point_at(&dir);
    // The `.cube` is whole, the JSON is not there: the preset is not listed and cannot be applied.
    assert!(lut_of(&dir, "killed-a14").is_file());
    assert!(!json_of(&dir, "killed-a14").exists());
    let lib = open(&dir);
    let rows = preset::list(&lib);
    assert!(
        rows.iter().all(|e| !e.id.contains("killed-a14")),
        "{rows:?}"
    );
    assert!(presets::find("killed-a14").is_err());
    // Installing again succeeds and lists it.
    assert_eq!(
        preset::install(&lib, with_lut("killed-a14"), Some(cube())).unwrap(),
        InstallOutcome::Installed {
            id: "killed-a14".to_string()
        }
    );
    assert!(json_of(&dir, "killed-a14").is_file());
    assert!(preset::list(&lib)
        .iter()
        .any(|e| e.id == "killed-a14@1.0.0" && e.state == PresetState::Ok && e.has_lut));
}

#[test]
fn s06_a58_a_kill_after_the_tombstone_is_finished_by_the_next_start() {
    let _g = ENV.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(dir) = common::kill_child() {
        point_at(&dir);
        let lib = open(&dir);
        preset::install(&lib, with_lut("killed-a58"), Some(cube())).unwrap();
        let _ = preset::delete(&lib, "killed-a58");
        return;
    }
    let dir = common::kill_rerun(
        "s06_a58_a_kill_after_the_tombstone_is_finished_by_the_next_start",
        "delete.after_tombstone",
    );
    point_at(&dir);
    // The tombstone row is there; the files are not yet gone.
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let deleted: i64 = db
        .query_row(
            "SELECT deleted FROM tombstones WHERE kind = 'preset' AND key = 'killed-a58'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(json_of(&dir, "killed-a58").is_file());
    assert!(lut_of(&dir, "killed-a58").is_file());
    drop(db);
    // The next start removes the JSON, then the LUT.
    let lib = open(&dir);
    assert!(!json_of(&dir, "killed-a58").exists());
    assert!(!lut_of(&dir, "killed-a58").exists());
    assert!(preset::list(&lib)
        .iter()
        .all(|e| !e.id.contains("killed-a58")));
    // A preset installed again afterwards is not removed by a later start.
    preset::install(&lib, with_lut("killed-a58"), Some(cube())).unwrap();
    drop(lib);
    let lib = open(&dir);
    assert!(json_of(&dir, "killed-a58").is_file());
    drop(lib);
}

#[test]
fn s06_a58_a_kill_after_the_json_still_gets_its_lut_removed_by_the_next_start() {
    let _g = ENV.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(dir) = common::kill_child() {
        point_at(&dir);
        let lib = open(&dir);
        preset::install(&lib, with_lut("killed-json"), Some(cube())).unwrap();
        let _ = preset::delete(&lib, "killed-json");
        return;
    }
    let dir = common::kill_rerun(
        "s06_a58_a_kill_after_the_json_still_gets_its_lut_removed_by_the_next_start",
        "delete.after_json",
    );
    point_at(&dir);
    assert!(!json_of(&dir, "killed-json").exists());
    assert!(lut_of(&dir, "killed-json").is_file());
    let _lib = open(&dir);
    assert!(!lut_of(&dir, "killed-json").exists());
}

#[test]
fn s06_a81_a_json_made_between_the_check_and_the_publish_is_left_alone() {
    let _g = ENV.lock().unwrap_or_else(|p| p.into_inner());
    let _fp = failpoint::Guard::new();
    let dir = common::tmp_dir("s06-race").canonicalize().unwrap();
    point_at(&dir);
    let lib = open(&dir);
    // Another process publishes `race-fp` (other content, no LUT) after our check and our `.cube`.
    let mut theirs = with_lut("race-fp");
    theirs.lut = None;
    let theirs_text = preset::to_canonical_json(&theirs);
    let target = json_of(&dir, "race-fp");
    let (t, text) = (target.clone(), theirs_text.clone());
    failpoint::set(
        "install.after_cube",
        failpoint::Action::Call(Box::new(move || {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&t)
            {
                use std::io::Write;
                f.write_all(text.as_bytes()).unwrap();
            }
        })),
    );
    let mut ours = with_lut("race-fp");
    ours.name = "Ours".to_string();
    let id = match preset::install(&lib, ours, Some(cube())).unwrap() {
        InstallOutcome::Installed { id } => id,
        other => panic!("{other:?}"),
    };
    assert_ne!(id, "race-fp");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), theirs_text);
    assert!(
        !lut_of(&dir, "race-fp").exists(),
        "our `.cube` was taken back"
    );
    assert!(json_of(&dir, &id).is_file() && lut_of(&dir, &id).is_file());
    // `preset_revs` was raised for the id we own only.
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let rows: Vec<String> = db
        .prepare("SELECT id FROM preset_revs")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows, vec![id]);
    let tmp: Vec<_> = std::fs::read_dir(dir.join("data/presets"))
        .unwrap()
        .chain(std::fs::read_dir(dir.join("data/presets/luts")).unwrap())
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(tmp.is_empty(), "{tmp:?}");
}
