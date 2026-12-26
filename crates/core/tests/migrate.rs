// SPDX-License-Identifier: GPL-3.0-or-later
//! v1 → library migration (S01 §3.6, cases A22–A25, A27, A36 without kills) and
//! `Library::resolve_photo` (S01 §3.5 "CLI").
//! Layout of every test: `<root>/data/library/` is the library, `<root>/data/<shoot>.sqlite` are the
//! v1 indexes (built with `index::Index`, closed unless a test says otherwise), `<root>/cache`.

mod common;

use rawflow_core::edit::{self, EditDoc};
use rawflow_core::index::Index;
use rawflow_core::library::{ExportState, Flag, Library, StateDoc};
use rawflow_core::presets;
use rawflow_core::render::{develop, quantize8};
use std::path::{Path, PathBuf};

struct World {
    root: PathBuf,
    lib: Library,
}

fn world(tag: &str) -> World {
    let root = common::tmp_dir(tag).canonicalize().unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let lib = Library::open_in(&root.join("data/library"), &root.join("cache")).unwrap();
    World { root, lib }
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

fn hex(seed: &str) -> String {
    blake3::hash(seed.as_bytes()).to_hex().to_string()
}

impl World {
    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn shoot_file(&self, shoot: &str) -> PathBuf {
        self.data().join(format!("{shoot}.sqlite"))
    }

    fn index(&self, shoot: &str) -> Index {
        let mut ix = Index::open(&self.shoot_file(shoot)).unwrap();
        ix.set_fingerprints(presets::fingerprints()); // as every v1 command does
        ix
    }

    fn tmp(&self) -> PathBuf {
        self.data().join("library/tmp")
    }

    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.data().join("library/library.db")).unwrap()
    }

    fn count(&self, table: &str) -> i64 {
        self.db()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// Row counts of every table a migration writes.
    fn counts(&self) -> Vec<i64> {
        [
            "photos",
            "paths",
            "state",
            "history",
            "exports",
            "migrations",
            "migration_sources",
        ]
        .iter()
        .map(|t| self.count(t))
        .collect()
    }

    fn tmp_is_empty(&self) -> bool {
        match std::fs::read_dir(self.tmp()) {
            Ok(mut rd) => rd.next().is_none(),
            Err(_) => true,
        }
    }

    fn history(&self, hash: &str) -> Vec<rawflow_core::library::HistoryEntry> {
        self.lib.history(hash).unwrap()
    }
}

/// A v1 photo with a fake path pair; returns its hash (BLAKE3 of the seed).
fn add(ix: &Index, id: &str, seed: &str) -> String {
    let hash = hex(seed);
    assert!(ix
        .add_photo(
            id,
            &format!("/orig/{id}.ARW"),
            &format!("/cache/{id}.ARW"),
            10,
            &hash
        )
        .unwrap());
    hash
}

fn current(lib: &Library, hash: &str) -> EditDoc {
    match lib.state(hash).unwrap().document {
        StateDoc::Current(d) => d,
        other => panic!("not a current document: {other:?}"),
    }
}

// ---------- S01-A22 ----------

const CW: usize = 256;
const CH: usize = 128;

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

/// The chart of `golden.rs`.
fn chart() -> Vec<[f32; 3]> {
    let mut px = vec![[0.0; 3]; CW * CH];
    for y in 0..CH {
        for x in 0..CW {
            let t = x as f32 / (CW - 1) as f32;
            px[y * CW + x] = match y {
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

#[test]
fn s01_a22_migrated_documents_develop_to_the_v1_hashes() {
    let w = world("a22h");
    let ix = w.index("shoot");
    let files = ["edit-p1-flat.json", "edit-empty.json", "edit-v1-full.json"];
    let mut hashes = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let id = format!("P{i}");
        hashes.push(add(&ix, &id, &id));
        assert!(ix.set_edit(&id, &fixture(file)).unwrap());
    }
    drop(ix);
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 3));
    assert!(
        rep.skipped.is_empty() && rep.unreadable.is_empty(),
        "{rep:?}"
    );
    // `{}` is the implicit document; the other two are edited
    assert_eq!(current(&w.lib, &hashes[1]), edit::implicit());
    assert_ne!(current(&w.lib, &hashes[0]), edit::implicit());
    assert_ne!(current(&w.lib, &hashes[2]), edit::implicit());
    // stages 2-4 of a v1 document, read the way `golden.rs` reads it (S02's exact-maths mode)
    rawflow_core::render::set_exact_math(true);
    let develop_hash = |look: &rawflow_core::render::Look, v1doc: &rawflow_core::look::EditDoc| {
        // A v1 document is read (and migrated) as a v2 one over the schema-2 preset.
        let edit::Loaded::Current(d) = EditDoc::parse(&v1doc.to_json()).unwrap() else {
            panic!("a v1 document is never newer");
        };
        let p = edit::resolve(&look.preset, &d);
        let mut px = chart();
        let img = quantize8(&develop(
            &mut px,
            CW,
            CH,
            0.0,
            &p,
            look.lut.as_ref(),
            42,
            None,
            1.0,
        ));
        blake3::hash(img.as_raw()).to_hex().to_string()
    };
    let look = presets::load_all().remove("true-natural").unwrap();
    let mut got = Vec::new();
    for (file, hash) in files.iter().zip(&hashes) {
        let (mine, v1doc) = edit::to_v1(&current(&w.lib, hash)).unwrap();
        let direct = rawflow_core::look::EditDoc::from_json(&fixture(file)).unwrap();
        let from_library = develop_hash(&mine, &v1doc);
        assert_eq!(
            from_library,
            develop_hash(&look, &direct),
            "{file}: the migrated document develops as the v1 one"
        );
        got.push((format!("fixture/{file}@true-natural"), from_library));
    }
    if !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64")) {
        return common::skip(
            "platform",
            "v1 hashes are for macOS arm64; the document half ran",
        );
    }
    let recorded: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/v1-hashes.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for (key, hash) in got {
        assert_eq!(
            recorded["hashes"][&key].as_str(),
            Some(hash.as_str()),
            "{key}"
        );
    }
}

/// A P1/P2-era index: no `cull`, `reason`, `look_source` or P4 columns.
fn old_schema_index(path: &Path) {
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE photos(
           id TEXT PRIMARY KEY, src_path TEXT NOT NULL, cache_path TEXT NOT NULL,
           size INTEGER NOT NULL, blake3 TEXT NOT NULL,
           preset TEXT NOT NULL, edit_json TEXT NOT NULL, edit_hash TEXT NOT NULL,
           exported_hash TEXT, exported_at TEXT, export_path TEXT);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO photos(id, src_path, cache_path, size, blake3, preset, edit_json, edit_hash)
         VALUES('OLD1', '/orig/old1.ARW', '/cache/old1.ARW', 10, ?1, 'true-natural@1.0.0', '{\"exposure_ev\":0.3}', 'x')",
        [hex("old1")],
    )
    .unwrap();
}

#[test]
fn s01_a22_old_schema_index_migrates_with_defaults() {
    let w = world("a22o");
    old_schema_index(&w.shoot_file("old"));
    let before = std::fs::read(w.shoot_file("old")).unwrap();
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
    let h = hex("old1");
    let st = w.lib.state(&h).unwrap();
    assert_eq!(
        (st.flag, st.look_source.as_str(), st.reason.clone()),
        (Flag::None, "default", None)
    );
    let mut want = EditDoc::default();
    want.set("preset", "true-natural@1.0.0").unwrap();
    want.set("exposure_ev", "0.3").unwrap();
    assert_eq!(current(&w.lib, &h), want);
    assert_eq!(std::fs::read(w.shoot_file("old")).unwrap(), before);
}

#[test]
fn s01_a22_migrated_rows_carry_revisions_and_version_vectors() {
    let w = world("a22r");
    let ix = w.index("shoot");
    let both = add(&ix, "E1", "edited-flagged");
    ix.set_edit("E1", r#"{"exposure_ev":0.3}"#).unwrap();
    ix.set_cull("E1", "keep").unwrap();
    let edit_only = add(&ix, "E2", "edited");
    ix.set_edit("E2", r#"{"contrast":10}"#).unwrap();
    let flag_only = add(&ix, "F1", "flagged");
    ix.set_cull("F1", "reject").unwrap();
    let plain = add(&ix, "U1", "unedited");
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    let dev = w.lib.device_id();
    let row = |h: &str| -> (i64, i64, String, String) {
        w.db()
            .query_row(
                "SELECT rev_edit, rev_flag, vv_edit, vv_flag FROM state WHERE hash = ?1",
                [h],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
    };
    let one = format!("{{\"{dev}\":1}}");
    assert_eq!(row(&both), (1, 1, one.clone(), one.clone()));
    assert_eq!(row(&edit_only), (1, 0, one.clone(), "{}".to_string()));
    assert_eq!(row(&flag_only), (0, 1, "{}".to_string(), one));
    assert_eq!(row(&plain), (0, 0, "{}".to_string(), "{}".to_string()));
    // the edited photo's history is one `migrate` entry, as the cursor; the unedited one has none
    let hist = w.history(&both);
    assert_eq!(hist.len(), 1);
    assert_eq!(
        (hist[0].origin.as_str(), hist[0].is_cursor),
        ("migrate", true)
    );
    assert!(w.history(&plain).is_empty());
    assert_eq!(w.lib.state(&both).unwrap().flag, Flag::Pick);
    assert_eq!(w.lib.state(&flag_only).unwrap().flag, Flag::Reject);
}

// ---------- S01-A23 ----------

#[test]
fn s01_a23_flags_looks_and_exports_are_carried() {
    let w = world("a23");
    let ix = w.index("shoot");
    let keep = add(&ix, "K", "keep");
    ix.set_cull("K", "keep").unwrap();
    let reject = add(&ix, "R", "reject");
    ix.set_cull("R", "reject").unwrap();
    let none = add(&ix, "N", "none");
    ix.set_look("N", "true-natural@1.0.0", "auto", Some("a sunset"))
        .unwrap();
    let manual = add(&ix, "M", "manual");
    ix.set_look("M", "true-natural@1.0.0", "manual", None)
        .unwrap();
    // exports: up to date, changed since, never
    let fresh = add(&ix, "X1", "exported");
    ix.mark_exported(
        "X1",
        &ix.get("X1").unwrap().unwrap().edit_hash,
        "/out/x1.jpg",
    )
    .unwrap();
    let stale = add(&ix, "X2", "stale");
    ix.mark_exported(
        "X2",
        &ix.get("X2").unwrap().unwrap().edit_hash,
        "/out/x2.jpg",
    )
    .unwrap();
    ix.set_edit("X2", r#"{"exposure_ev":0.5}"#).unwrap();
    let never = add(&ix, "X3", "never");
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    let flag = |h: &str| w.lib.state(h).unwrap().flag;
    assert_eq!(flag(&keep), Flag::Pick);
    assert_eq!(flag(&reject), Flag::Reject);
    assert_eq!(flag(&none), Flag::None);
    let st = w.lib.state(&none).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("auto", Some("a sunset"))
    );
    assert_eq!(w.lib.state(&manual).unwrap().look_source, "manual");
    assert_eq!(w.lib.export_state(&fresh).unwrap(), ExportState::Exported);
    assert_eq!(w.lib.export_state(&stale).unwrap(), ExportState::Changed);
    assert_eq!(w.lib.export_state(&never).unwrap(), ExportState::Left);
    let rows = w.lib.export_rows().unwrap();
    assert_eq!(rows.len(), 2);
    let edit_hash = |p: &str| {
        rows.iter()
            .find(|r| r.path == Path::new(p))
            .unwrap()
            .edit_hash
            .clone()
    };
    assert_eq!(edit_hash("/out/x1.jpg"), w.lib.edit_hash(&fresh).unwrap());
    assert!(edit_hash("/out/x1.jpg").is_some());
    assert_eq!(edit_hash("/out/x2.jpg"), None, "v1 was out of date");
}

/// S01-A23: a shoot v1 has not opened since the pipeline changed keeps two old, equal hashes.
#[test]
fn s01_a23_an_export_of_an_older_pipeline_reads_as_changed() {
    let w = world("a23v");
    let ix = w.index("shoot");
    let (old, now) = (add(&ix, "O", "old"), add(&ix, "C", "current"));
    let hash_now = ix.get("C").unwrap().unwrap().edit_hash;
    ix.mark_exported("C", &hash_now, "/out/c.jpg").unwrap();
    ix.mark_exported("O", "x", "/out/o.jpg").unwrap();
    let row = ix.get("O").unwrap().unwrap();
    drop(ix);
    // the hash the previous pipeline version stored for the same preset and edit
    let fp = &presets::fingerprints()[row.preset.split('@').next().unwrap()];
    let hash_with = |version: u32| {
        let mut h = blake3::Hasher::new();
        for part in [fp.as_bytes(), &[0], row.edit_json.as_bytes(), &[0]] {
            h.update(part);
        }
        h.update(&version.to_le_bytes());
        h.finalize().to_hex().to_string()
    };
    let version = rawflow_core::index::PIPELINE_VERSION;
    assert_eq!(hash_with(version), row.edit_hash, "the formula is v1's");
    rusqlite::Connection::open(w.shoot_file("shoot"))
        .unwrap()
        .execute(
            "UPDATE photos SET edit_hash = ?1, exported_hash = ?1 WHERE id = 'O'",
            [hash_with(version - 1)],
        )
        .unwrap();
    w.lib.migrate_v1(false).unwrap();
    assert_eq!(w.lib.export_state(&old).unwrap(), ExportState::Changed);
    assert_eq!(w.lib.export_state(&now).unwrap(), ExportState::Exported);
    let rows = w.lib.export_rows().unwrap();
    let o = rows.iter().find(|r| r.path == Path::new("/out/o.jpg"));
    assert_eq!(o.unwrap().edit_hash, None);
}

// ---------- S01-A24 ----------

#[test]
fn s01_a24_one_hash_in_two_shoots_keeps_the_first_edit() {
    let w = world("a24");
    for (shoot, ev) in [("alpha", "0.3"), ("beta", "0.7"), ("gamma", "0.3")] {
        let ix = w.index(shoot);
        add(&ix, "S1", "shared");
        ix.set_edit("S1", &format!(r#"{{"exposure_ev":{ev}}}"#))
            .unwrap();
    }
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (3, 3));
    let h = hex("shared");
    let mut want = EditDoc::default();
    want.set("preset", "true-natural@1.0.0").unwrap();
    want.set("exposure_ev", "0.3").unwrap();
    assert_eq!(
        current(&w.lib, &h),
        want,
        "the first shoot (by name) is current"
    );
    let hist = w.history(&h);
    assert_eq!(
        hist.iter().map(|e| e.origin.as_str()).collect::<Vec<_>>(),
        ["migrate_other", "migrate"],
        "gamma equals the current document and adds nothing"
    );
    assert!(hist[0].pinned && !hist[0].is_cursor);
    assert_eq!(hist[0].label.as_deref(), Some("beta"));
    assert!(hist[1].is_cursor);
    let mut other = want.clone();
    other.set("exposure_ev", "0.7").unwrap();
    assert_eq!(hist[0].document, StateDoc::Current(other));
    assert_eq!(w.lib.state(&h).unwrap().rev_edit, 1);
}

// ---------- S01-A25 ----------

fn file_hashes(dir: &Path, stem: &str) -> Vec<(String, Option<String>)> {
    ["", "-wal", "-shm"]
        .iter()
        .map(|ext| {
            let name = format!("{stem}.sqlite{ext}");
            let h = std::fs::read(dir.join(&name))
                .ok()
                .map(|b| blake3::hash(&b).to_hex().to_string());
            (name, h)
        })
        .collect()
}

#[test]
fn s01_a25_v1_files_are_not_touched() {
    let w = world("a25");
    // `open` keeps its -wal and -shm: the index is read through a copy of all three files
    let open = w.index("open");
    add(&open, "O1", "o1");
    open.set_edit("O1", r#"{"exposure_ev":0.3}"#).unwrap();
    assert!(
        w.data().join("open.sqlite-wal").exists(),
        "the test needs a -wal"
    );
    let closed = w.index("closed");
    add(&closed, "C1", "c1");
    drop(closed);
    let before = [
        file_hashes(&w.data(), "open"),
        file_hashes(&w.data(), "closed"),
    ];
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (2, 2));
    assert_eq!(
        [
            file_hashes(&w.data(), "open"),
            file_hashes(&w.data(), "closed")
        ],
        before
    );
    assert!(w.tmp_is_empty());
    assert_eq!(
        w.lib.state(&hex("o1")).unwrap().rev_edit,
        1,
        "the edit still in the -wal was read"
    );
    drop(open);
}

// ---------- S01-A27 ----------

#[test]
fn s01_a27_bad_rows_are_skipped_or_kept_unreadable() {
    let w = world("a27");
    let ix = w.index("shoot");
    // an empty hash
    ix.add_photo("EMPTY", "/orig/e.ARW", "/cache/e.ARW", 10, "")
        .unwrap();
    ix.set_cull("EMPTY", "keep").unwrap();
    // an edit out of range, a preset that is not an id@version
    let range = add(&ix, "RANGE", "range");
    ix.set_look("RANGE", "true-natural@1.0.0", "auto", Some("why"))
        .unwrap();
    ix.set_edit("RANGE", r#"{"exposure_ev":99}"#).unwrap();
    ix.set_cull("RANGE", "keep").unwrap();
    let preset = add(&ix, "PRESET", "preset");
    ix.set_edit("PRESET", r#"{"exposure_ev":0.3}"#).unwrap();
    ix.set_look("PRESET", "my_look@1", "manual", None).unwrap();
    ix.set_cull("PRESET", "reject").unwrap();
    drop(ix);
    // a dry run reports and writes nothing
    let dry = w.lib.migrate_v1(true).unwrap();
    assert_eq!((dry.shoots, dry.photos), (1, 2));
    assert_eq!(w.counts(), vec![0; 7]);
    assert!(w.tmp_is_empty());
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!(rep, dry, "the dry run reported what the run did");
    assert_eq!((rep.shoots, rep.photos), (1, 2));
    assert_eq!(rep.skipped.len(), 1);
    assert_eq!(
        (rep.skipped[0].source.as_str(), rep.skipped[0].id.as_str()),
        ("shoot.sqlite", "EMPTY")
    );
    assert_eq!(rep.unreadable.len(), 2);
    for (h, edit_json, preset_ref) in [
        (&range, r#"{"exposure_ev":99}"#, "true-natural@1.0.0"),
        (&preset, r#"{"exposure_ev":0.3}"#, "my_look@1"),
    ] {
        let st = w.lib.state(h).unwrap();
        assert_eq!(
            st.document,
            StateDoc::Current(edit::implicit()),
            "{edit_json}"
        );
        assert_ne!(st.flag, Flag::None, "the flag migrates");
        assert_eq!(st.paths.len(), 2, "the paths migrate");
        assert_eq!(st.rev_edit, 0);
        let kept = w
            .history(h)
            .into_iter()
            .find(|e| e.origin == "unreadable")
            .unwrap();
        assert!(kept.pinned && !kept.readable);
        let StateDoc::Unreadable { text: kept_text } = kept.document else {
            panic!("not unreadable");
        };
        // the v1 `preset` column and `edit_json` text, both as they were
        let both: serde_json::Value = serde_json::from_str(&kept_text).unwrap();
        assert_eq!(both["edit_json"], edit_json);
        assert_eq!(both["preset"], preset_ref);
    }
    assert_eq!(w.lib.state(&range).unwrap().flag, Flag::Pick);
    // an unreadable row still carries its look
    let st = w.lib.state(&range).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("auto", Some("why"))
    );
    assert_eq!(w.lib.state(&preset).unwrap().look_source, "manual");
    assert_eq!(w.lib.state(&preset).unwrap().flag, Flag::Reject);
    let status: (String, Option<String>) = w
        .db()
        .query_row(
            "SELECT status, hash FROM migrations WHERE row_id = 'EMPTY'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, ("skipped".to_string(), None));
    // unchanged: nothing is retried; the index changes: the skipped row is read again
    assert_eq!(w.lib.migrate_v1(false).unwrap().photos, 0);
    let db = rusqlite::Connection::open(w.shoot_file("shoot")).unwrap();
    db.execute(
        "UPDATE photos SET blake3 = ?1 WHERE id = 'EMPTY'",
        [hex("empty-fixed")],
    )
    .unwrap();
    drop(db);
    let again = w.lib.migrate_v1(false).unwrap();
    assert_eq!((again.shoots, again.photos), (1, 1));
    assert!(again.skipped.is_empty());
    assert_eq!(w.lib.state(&hex("empty-fixed")).unwrap().flag, Flag::Pick);
}

// ---------- S01-A36, the half without a kill ----------

#[test]
fn s01_a36_an_unchanged_index_is_not_copied_again() {
    let w = world("a36");
    let ix = w.index("shoot");
    add(&ix, "A", "a");
    drop(ix);
    // a leftover of a killed run is deleted at the start of the next run
    std::fs::create_dir_all(w.tmp()).unwrap();
    std::fs::write(w.tmp().join("shoot.sqlite"), b"half a copy").unwrap();
    std::fs::write(w.tmp().join("stray"), b"x").unwrap();
    assert_eq!(w.lib.migrate_v1(false).unwrap().photos, 1);
    assert!(w.tmp_is_empty());
    let counts = w.counts();
    // the second run copies and opens nothing: library/tmp/ is not even created
    std::fs::remove_dir_all(w.tmp()).unwrap();
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (0, 0));
    assert!(!w.tmp().exists(), "nothing was copied");
    assert_eq!(w.counts(), counts);
    // a new import changes the index: its rows are picked up
    let ix = w.index("shoot");
    add(&ix, "B", "b");
    drop(ix);
    let rep = w.lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
    assert_eq!(w.count("photos"), 2);
    assert!(w.tmp_is_empty());
}

// ---------- resolve_photo (S01 §3.5 "CLI") ----------

#[test]
fn resolve_photo_hash() {
    let w = world("rp-hash");
    let ix = w.index("shoot");
    let h = add(&ix, "A", "a");
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    assert_eq!(w.lib.resolve_photo(&h, None).unwrap(), h);
    assert_eq!(w.lib.resolve_photo(&h, Some("other")).unwrap(), h);
    let e = w.lib.resolve_photo(&hex("nobody"), None).unwrap_err();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");
    // upper case is not a hash; it is read as a path, which is missing
    let e = w.lib.resolve_photo(&h.to_uppercase(), None).unwrap_err();
    assert_eq!(e.code(), "E_ARG");
}

#[test]
fn resolve_photo_shoot_and_id() {
    let w = world("rp-id");
    let ix = w.index("morning");
    let a = add(&ix, "DSC01", "a");
    ix.add_photo("EMPTY", "/o/e.ARW", "/c/e.ARW", 1, "")
        .unwrap();
    drop(ix);
    let ix = w.index("evening");
    let b = add(&ix, "DSC01", "b");
    drop(ix);
    // not migrated yet: nothing resolves through `migrations`
    assert_eq!(
        w.lib
            .resolve_photo("morning/DSC01", None)
            .unwrap_err()
            .code(),
        "E_ARG"
    );
    w.lib.migrate_v1(false).unwrap();
    assert_eq!(w.lib.resolve_photo("morning/DSC01", None).unwrap(), a);
    assert_eq!(w.lib.resolve_photo("evening/DSC01", None).unwrap(), b);
    assert_eq!(w.lib.resolve_photo("DSC01", Some("morning")).unwrap(), a);
    assert_eq!(w.lib.resolve_photo("DSC01", Some("evening")).unwrap(), b);
    // the shoot of a path form wins over the global option
    assert_eq!(
        w.lib
            .resolve_photo("morning/DSC01", Some("evening"))
            .unwrap(),
        a
    );
    for (arg, shoot) in [
        ("morning/DSC99", None),
        ("DSC99", Some("morning")),
        ("DSC01", Some("unknown-shoot")),
        ("morning/EMPTY", None),
        ("EMPTY", Some("morning")),
    ] {
        let e = w.lib.resolve_photo(arg, shoot).unwrap_err();
        assert_eq!(e.code(), "E_ARG", "{arg} {shoot:?}");
    }
}

#[test]
fn resolve_photo_path() {
    let w = world("rp-path");
    let photos = w.root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    w.lib.add_folder(&photos).unwrap();
    let a = photos.join("a.ARW");
    std::fs::write(&a, [3u8; 64]).unwrap();
    let h = w.lib.resolve_photo(a.to_str().unwrap(), None).unwrap();
    assert_eq!(h, rawflow_core::shoot::hash_file(&a).unwrap());
    assert_eq!(
        w.lib
            .resolve_photo(a.to_str().unwrap(), Some("any"))
            .unwrap(),
        h
    );
    // a missing file, and a file outside every added folder
    let e = w.lib.resolve_photo("/no/such.ARW", None).unwrap_err();
    assert_eq!(e.code(), "E_ARG");
    let outside = w.root.join("elsewhere.ARW");
    std::fs::write(&outside, [4u8; 64]).unwrap();
    let e = w
        .lib
        .resolve_photo(outside.to_str().unwrap(), None)
        .unwrap_err();
    assert_eq!(e.code(), "E_ARG");
    assert_eq!(w.count("photos"), 1, "nothing was written for the errors");
}

#[test]
fn resolve_photo_src_path_of_a_migrated_photo() {
    let w = world("rp-src");
    let photos = w.root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    let src = photos.join("m.ARW");
    std::fs::write(&src, [9u8; 64]).unwrap();
    let hash = rawflow_core::shoot::hash_file(&src).unwrap();
    let ix = w.index("shoot");
    ix.add_photo("M1", src.to_str().unwrap(), "/cache/m1.ARW", 64, &hash)
        .unwrap();
    ix.set_cull("M1", "reject").unwrap();
    drop(ix);
    w.lib.add_folder(&photos).unwrap();
    w.lib.migrate_v1(false).unwrap();
    let st = w.lib.state(&hash).unwrap();
    assert_eq!(st.flag, Flag::Reject);
    assert!(!st.offline, "present = the file exists now");
    assert_eq!(
        w.lib.resolve_photo(src.to_str().unwrap(), None).unwrap(),
        hash
    );
    assert_eq!(w.lib.resolve_photo("shoot/M1", None).unwrap(), hash);
}

#[test]
fn resolve_photo_src_path_without_an_added_folder() {
    let w = world("rp-nofolder");
    let src = w.root.join("photos/m.ARW");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    std::fs::write(&src, [8u8; 64]).unwrap();
    let hash = rawflow_core::shoot::hash_file(&src).unwrap();
    let ix = w.index("shoot");
    ix.add_photo("M1", src.to_str().unwrap(), "/cache/m1.ARW", 64, &hash)
        .unwrap();
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    assert_eq!(
        w.lib.resolve_photo(src.to_str().unwrap(), None).unwrap(),
        hash
    );
    // a file the migration never saw is still outside every folder
    let other = w.root.join("photos/other.ARW");
    std::fs::write(&other, [1u8; 64]).unwrap();
    let e = w.lib.resolve_photo(other.to_str().unwrap(), None);
    assert_eq!(e.unwrap_err().code(), "E_ARG");
}

#[cfg(unix)]
#[test]
fn resolve_photo_src_path_through_a_symlinked_parent() {
    let w = world("rp-symlink");
    let real = w.root.join("real");
    std::fs::create_dir_all(real.join("dir")).unwrap();
    let file = real.join("dir/m.ARW");
    std::fs::write(&file, [6u8; 64]).unwrap();
    let link = w.root.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let hash = rawflow_core::shoot::hash_file(&file).unwrap();
    let ix = w.index("shoot");
    let via_link = link.join("dir/m.ARW");
    ix.add_photo("M1", via_link.to_str().unwrap(), "", 64, &hash)
        .unwrap();
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    for p in [&via_link, &file] {
        assert_eq!(
            w.lib.resolve_photo(p.to_str().unwrap(), None).unwrap(),
            hash
        );
    }
}

#[test]
fn resolve_photo_bare_id_uses_the_most_recent_shoot() {
    let w = world("rp-default");
    let ix = w.index("older");
    let old = add(&ix, "D1", "older-d1");
    drop(ix);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let ix = w.index("newer");
    let new = add(&ix, "D1", "newer-d1");
    drop(ix);
    w.lib.migrate_v1(false).unwrap();
    assert_eq!(w.lib.resolve_photo("D1", None).unwrap(), new);
    assert_eq!(w.lib.resolve_photo("D1", Some("older")).unwrap(), old);
    assert_eq!(w.lib.resolve_photo("older/D1", None).unwrap(), old);
    assert_eq!(w.lib.resolve_photo("D9", None).unwrap_err().code(), "E_ARG");
}

#[cfg(unix)]
#[test]
fn s01_a27_an_index_that_cannot_be_copied_is_skipped_and_the_run_goes_on() {
    use std::os::unix::fs::PermissionsExt;
    let w = world("a27-copy");
    let ix = w.index("good");
    add(&ix, "G1", "g1");
    drop(ix);
    let bad = w.shoot_file("bad");
    std::fs::write(&bad, b"not a database").unwrap();
    std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).unwrap();
    // a directory with the extension is not an index at all
    std::fs::create_dir_all(w.data().join("dir.sqlite")).unwrap();
    let rep = w.lib.migrate_v1(false).unwrap();
    std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert_eq!(
        (rep.skipped[0].source.as_str(), rep.skipped[0].id.as_str()),
        ("bad.sqlite", "")
    );
    assert!(w.tmp_is_empty());
}

#[test]
fn s01_a22_a_relative_library_dir_still_finds_the_indexes() {
    let w = world("a22-rel");
    let ix = w.index("shoot");
    add(&ix, "R1", "r1");
    drop(ix);
    let back = std::env::current_dir().unwrap();
    std::env::set_current_dir(w.data()).unwrap();
    let lib = Library::open_in(Path::new("library"), &w.root.join("cache"));
    std::env::set_current_dir(back).unwrap();
    let rep = lib.unwrap().migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
}
