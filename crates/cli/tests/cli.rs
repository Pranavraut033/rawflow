// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI is a thin wrapper: each test runs the built binary with `RAWFLOW_DATA_DIR`,
//! `RAWFLOW_CACHE_DIR` and `HOME` pointing at a fresh temp dir, and compares what it prints and
//! leaves behind with what the core calls give on their own. Cases: S01-A34, A37, A38, S04-A58,
//! S08-A32, A51.

#[path = "../../core/tests/common/temp.rs"]
mod temp;

use rawflow_core::edit::implicit;
use rawflow_core::export::{ExportSettings, MetadataMode, Resize, Scope};
use rawflow_core::index::Index;
use rawflow_core::library::{ItemKey, Library, PhotoInfo, Query, StateDoc};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Env {
    root: PathBuf,
    data: PathBuf,
    cache: PathBuf,
    home: PathBuf,
}

impl Env {
    fn new(tag: &str) -> Env {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "rawflow-cli-{tag}-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        temp::remove_at_end(&root);
        let e = Env {
            data: root.join("data"),
            cache: root.join("cache"),
            home: root.join("home"),
            root,
        };
        for d in [&e.data, &e.cache, &e.home] {
            std::fs::create_dir_all(d).unwrap();
        }
        e
    }

    /// (exit code, the envelope on stdout)
    fn rf(&self, args: &[&str]) -> (i32, Value) {
        let o = Command::new(env!("CARGO_BIN_EXE_rawflow"))
            .arg("--json")
            .args(args)
            .env("RAWFLOW_DATA_DIR", &self.data)
            .env("RAWFLOW_CACHE_DIR", &self.cache)
            .env("HOME", &self.home)
            .env_remove("RAWFLOW_PHOTO_DIR")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        let v: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| {
            panic!(
                "{args:?}: not one JSON object ({e}): {out}\n{}",
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (o.status.code().unwrap_or(-1), v)
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (code, v) = self.rf(args);
        assert_eq!((code, &v["ok"]), (0, &json!(true)), "{args:?}: {v}");
        assert_eq!(v["schema"], json!(1), "{args:?}");
        v
    }

    /// The envelope of a command that must fail with core code `code`.
    fn fails(&self, args: &[&str], code: &str) -> Value {
        let (exit, v) = self.rf(args);
        assert_eq!(exit, 1, "{args:?}: {v}");
        assert_eq!(
            (&v["ok"], &v["code"]),
            (&json!(false), &json!(code)),
            "{args:?}: {v}"
        );
        assert_eq!(v["schema"], json!(1), "{args:?}");
        v
    }

    fn lib(&self) -> Library {
        Library::open_in(&self.data.join("library"), &self.cache).unwrap()
    }

    /// A v1 shoot `s` of `n` fake ARWs (`DSC0000<k>.ARW`) in `card`; returns the card folder.
    fn shoot(&self, n: u8, first: Option<&Path>) -> PathBuf {
        let card = self.root.join("card");
        std::fs::create_dir_all(&card).unwrap();
        for k in 1..=n {
            let f = card.join(format!("DSC0000{k}.ARW"));
            match first.filter(|_| k == 1) {
                Some(raw) => {
                    std::fs::copy(raw, &f).unwrap();
                }
                None => write_rand(&f, 50_000, k),
            }
        }
        self.ok(&["--shoot", "s", "import", card.to_str().unwrap()]);
        card
    }

    fn hash(&self, photo: &str) -> String {
        let v = self.ok(&["photo", "show", photo]);
        v["hash"].as_str().unwrap().to_string()
    }
}

fn write_rand(p: &Path, n: usize, seed: u8) {
    let mut x = u32::from(seed).wrapping_mul(2_654_435_761) | 1;
    let v: Vec<u8> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect();
    std::fs::write(p, v).unwrap();
}

/// Every file of the v1 indexes (`*.sqlite`, `-wal`, `-shm`) with its bytes.
fn v1_files(data: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(data)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".sqlite"))
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

/// One ARW from `RAWFLOW_SAMPLES` (never the card at /Volumes/Sony A6100), if there is one.
fn sample_arw() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("RAWFLOW_SAMPLES")?);
    if dir.starts_with("/Volumes/Sony A6100") {
        return None;
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            !hidden && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw"))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

fn state_json(lib: &Library, hash: &str) -> Value {
    serde_json::to_value(lib.state(hash).unwrap()).unwrap()
}

// ---------- S01 ----------

#[test]
fn s01_a38_photo_and_edit_wrappers() {
    let e = Env::new("a38");
    let card = e.shoot(3, None);
    let h1 = e.hash("s/DSC00001");
    let h2 = e.hash("s/DSC00002");

    // `photo show <hash>` prints `state`.
    let shown = e.ok(&["photo", "show", &h1]);
    assert_eq!(shown["command"], json!("photo show"));
    assert_eq!(shown["state"], state_json(&e.lib(), &h1));

    // `photo rate <hash> 4`
    let v = e.ok(&["photo", "rate", &h1, "4"]);
    assert_eq!(
        (&v["command"], &v["rating"]),
        (&json!("photo rate"), &json!(4))
    );
    assert_eq!(e.lib().state(&h1).unwrap().rating, 4);

    // `photo flag <path> reject`, the `src_path` of a migrated photo
    let src = card.join("DSC00002.ARW");
    e.ok(&["photo", "flag", src.to_str().unwrap(), "reject"]);
    assert_eq!(state_json(&e.lib(), &h2)["flag"], json!("reject"));

    // `edit snapshot <shoot>/<id> --label x`
    e.ok(&["edit", "snapshot", "s/DSC00001", "--label", "x"]);
    let kept = e.lib().history(&h1).unwrap();
    assert!(
        kept.iter()
            .any(|h| h.pinned && h.label.as_deref() == Some("x")),
        "{kept:?}"
    );
    let listed = e.ok(&["edit", "history", &h1]);
    assert_eq!(listed["history"], serde_json::to_value(&kept).unwrap());

    // `--shoot s edit reset <id>` resets the same photo as `edit reset s/<id>`
    for (args, id) in [
        (vec!["--shoot", "s", "edit", "reset", "DSC00001"], "bare"),
        (vec!["edit", "reset", "s/DSC00001"], "qualified"),
    ] {
        e.ok(&["edit", "set", "s/DSC00001", "exposure_ev=0.3"]);
        assert_ne!(
            state_json(&e.lib(), &h1)["document"],
            json!({ "Current": implicit() }),
            "{id}"
        );
        let v = e.ok(&args);
        assert_eq!(v["changed"], json!(true), "{id}");
        assert_eq!(
            e.lib().state(&h1).unwrap().document,
            StateDoc::Current(implicit())
        );
        assert_eq!(v["hash"], json!(h1), "{id}");
    }
    // undo / redo / restore are one core call each
    let v = e.ok(&["edit", "undo", &h1]);
    assert_eq!(v["changed"], json!(true));
    e.ok(&["edit", "redo", &h1]);
    let first_seq = e.lib().history(&h1).unwrap().last().unwrap().seq;
    e.ok(&["edit", "restore", &h1, &first_seq.to_string()]);
    e.fails(&["edit", "restore", &h1, "99999"], "E_HISTORY_UNKNOWN");

    // Errors: nothing is written.
    let before = (e.lib().state(&h1).unwrap(), e.lib().history(&h1).unwrap());
    let v = e.fails(&["photo", "rate", &h1, "6"], "E_ARG");
    assert_eq!(v["command"], json!("photo rate"));
    e.fails(&["photo", "rate", &h1, "300"], "E_ARG");
    e.fails(&["photo", "rate", &h1, "-1"], "E_ARG");
    e.fails(&["photo", "flag", &h1, "maybe"], "E_ARG");
    let long = "x".repeat(81);
    e.fails(&["edit", "snapshot", &h1, "--label", &long], "E_ARG");
    e.fails(&["edit", "set", &h1, "vibrancy=1"], "E_ARG");
    e.fails(&["photo", "show", "/no/such.ARW"], "E_ARG");
    e.fails(&["photo", "show", &"a".repeat(64)], "E_PHOTO_UNKNOWN");
    let after = (e.lib().state(&h1).unwrap(), e.lib().history(&h1).unwrap());
    assert_eq!(before, after);

    // the other `photo` commands print what the core call gives
    let v = e.ok(&["photo", "export-state", &h1]);
    assert_eq!(v["export_state"], json!("left"));
}

#[test]
fn s01_a34_v1_commands_change_the_library_only() {
    let e = Env::new("a34");
    let sample = sample_arw();
    e.shoot(2, sample.as_deref());
    let h1 = e.hash("s/DSC00001");
    let frozen = v1_files(&e.data);
    assert!(!frozen.is_empty());

    // `edit set` changes the document and leaves `look_source`.
    let rev = state_json(&e.lib(), &h1)["rev_edit"].as_u64().unwrap();
    e.ok(&[
        "edit",
        "set",
        "s/DSC00001",
        "exposure_ev=0.3",
        "contrast=10",
    ]);
    let st = state_json(&e.lib(), &h1);
    assert_eq!(st["look_source"], json!("default"));
    assert_eq!(st["rev_edit"].as_u64().unwrap(), rev + 1, "{st}");

    // `cull set` sets the library flag.
    let v = e.ok(&["--shoot", "s", "cull", "set", "DSC00001", "reject"]);
    assert_eq!(v["cull"], json!("reject"));
    assert_eq!(state_json(&e.lib(), &h1)["flag"], json!("reject"));
    e.ok(&["cull", "set", "s/DSC00001", "clear"]);
    assert_eq!(state_json(&e.lib(), &h1)["flag"], json!("none"));

    // `look auto` stores `look_source = auto` and its reason (a decodable RAW is needed).
    let (code, v) = e.rf(&["look", "auto", "s/DSC00001", "--no-clip"]);
    let st = state_json(&e.lib(), &h1);
    if sample.is_some() {
        assert_eq!((code, &v["decided"]), (0, &json!(1)), "{v}");
        assert_eq!(st["look_source"], json!("auto"), "{st}");
        assert!(
            st["reason"].as_str().is_some_and(|r| r.contains(" — ")),
            "{st}"
        );
    } else {
        eprintln!("SKIP look auto decision: RAWFLOW_SAMPLES unset");
        assert_eq!(
            (code, v["failed"].as_array().map(Vec::len)),
            (3, Some(1)),
            "{v}"
        );
        assert_eq!(st["look_source"], json!("default"));
    }

    // Every v1 index file is byte-identical afterwards.
    assert_eq!(v1_files(&e.data), frozen);
}

#[test]
fn s01_a37_library_flag_wins_over_v1_cull_in_backup() {
    let e = Env::new("a37");
    let card = e.shoot(3, None);
    // v1 `cull` of DSC00003 is `reject`; the library will say otherwise.
    {
        let ix = Index::open(&e.data.join("s.sqlite")).unwrap();
        assert!(ix.set_cull("DSC00003", "reject").unwrap());
    }
    // DSC00002: library `reject`, v1 `cull` empty. DSC00003: library none, v1 `cull` reject.
    e.ok(&["photo", "flag", "s/DSC00002", "reject"]);
    e.ok(&["photo", "flag", "s/DSC00003", "none"]);
    let _ = card;
    let out = e.root.join("backup");
    let dir = out.to_str().unwrap();
    let v = e.ok(&["--shoot", "s", "backup", "--local", dir]);
    assert_eq!(v["selected"], json!(2), "{v}");
    let v = e.ok(&["--shoot", "s", "backup", "--local", dir, "--rejects"]);
    assert_eq!(v["selected"], json!(3), "{v}");
    assert!(out.join("s/rejects/DSC00002.ARW").exists());
    assert!(!out.join("s/rejects/DSC00003.ARW").exists());
    assert!(out.join("s/DSC00003.ARW").exists());
}

/// S04-A32 is S01-A37 through `backup::card_files`: the library flag wins over the v1 `cull`.
#[test]
fn s04_a32_card_files_take_the_library_reject_flag() {
    s01_a37_library_flag_wins_over_v1_cull_in_backup();
}

#[test]
fn s04_a56_unreadable_library_stops_backup_and_unknown_photo_keeps_v1_cull() {
    let e = Env::new("a56");
    e.shoot(2, None);
    {
        let ix = Index::open(&e.data.join("s.sqlite")).unwrap();
        assert!(ix.set_cull("DSC00002", "reject").unwrap());
    }
    // A library that does not hold the photo (its v1 row was never brought in): v1 `cull` stands.
    e.ok(&["library", "folders"]);
    let out = e.root.join("backup");
    let dir = out.to_str().unwrap();
    let v = e.ok(&["--shoot", "s", "backup", "--local", dir, "--rejects"]);
    assert_eq!(v["selected"], json!(2), "{v}");
    assert!(out.join("s/rejects/DSC00002.ARW").exists());
    assert!(out.join("s/DSC00001.ARW").exists());

    // An unreadable library aborts the command before any upload; it is never read as "not rejected".
    let out2 = e.root.join("backup2");
    let lib_db = e.data.join("library/library.db");
    for f in ["library.db-wal", "library.db-shm"] {
        let _ = std::fs::remove_file(e.data.join("library").join(f));
    }
    std::fs::write(&lib_db, b"not a database, not at all, just bytes........").unwrap();
    let (code, v) = e.rf(&["--shoot", "s", "backup", "--local", out2.to_str().unwrap()]);
    assert_ne!(code, 0, "{v}");
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(!out2.join("s").exists(), "nothing uploaded: {v}");
}

// ---------- S04 ----------

/// A folder of originals: `A.ARW`, `A.JPG` (a pair) and `B.ARW`, all fake bytes.
fn originals(e: &Env) -> PathBuf {
    let dir = e.root.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    write_rand(&dir.join("A.ARW"), 30_000, 1);
    write_rand(&dir.join("A.JPG"), 20_000, 2);
    write_rand(&dir.join("B.ARW"), 30_000, 3);
    dir
}

#[test]
fn s04_a58_library_commands_equal_the_core_calls() {
    let e = Env::new("a58");
    let dir = originals(&e);
    let dir_s = dir.to_str().unwrap();

    // The same calls on a second, fresh library.
    let twin = Env::new("a58-twin");
    let core = Library::open_in(&twin.data.join("library"), &twin.cache).unwrap();
    let never = AtomicBool::new(false);

    let v = e.ok(&["library", "add", dir_s]);
    let id = core.add_folder(&dir).unwrap();
    assert_eq!(v["folder"], json!(id));
    assert_eq!(
        e.ok(&["library", "folders"])["folders"],
        serde_json::to_value(core.folders().unwrap()).unwrap()
    );

    let v = e.ok(&["library", "scan", &id.to_string()]);
    let want = core.scan(id, false, &|_| {}, &never).unwrap();
    assert_eq!(v["report"], serde_json::to_value(want).unwrap());

    let v = e.ok(&["library", "hash", "--max", "2"]);
    let want = core
        .hash_pending(2, &[], &|_, _| {}, &|_| {}, &never)
        .unwrap();
    assert_eq!(v["report"], serde_json::to_value(want).unwrap());

    let v = e.ok(&["library", "query", "--min-rating", "3"]);
    let q = Query {
        filter: rawflow_core::library::Filter {
            min_rating: 3,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        v["items"],
        serde_json::to_value(core.query(&q).unwrap()).unwrap()
    );
    let all = e.ok(&["library", "query"]);
    assert_eq!(
        all["items"],
        serde_json::to_value(core.query(&Query::default()).unwrap()).unwrap()
    );

    // The paired JPEG is listed only when asked for.
    e.ok(&["library", "scan", &id.to_string(), "--paired-jpegs"]);
    let v = e.ok(&["library", "query", "--paired-jpegs", "--kind", "jpeg"]);
    let names: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["name"].as_str())
        .collect();
    assert_eq!(names, ["A.JPG"], "{v}");
    let v = e.ok(&["library", "query", "--kind", "jpeg"]);
    assert_eq!(v["items"], json!([]));

    // Errors.
    e.fails(&["library", "query", "--min-rating", "6"], "E_ARG");
    e.fails(&["library", "query", "--min-rating", "999"], "E_ARG");
    e.fails(&["library", "query", "--sort", "size"], "E_ARG");
    e.fails(&["library", "hash", "--max", "0"], "E_ARG");
    e.fails(&["library", "hash", "--max", "-1"], "E_ARG");
    e.fails(&["library", "scan", "99"], "E_ARG");
    let before = e.ok(&["library", "folders"])["folders"].clone();
    e.fails(&["library", "add", "/no/such/dir"], "E_FOLDER_MISSING");
    assert_eq!(e.ok(&["library", "folders"])["folders"], before);

    // `library remove` is `remove_folder`: the folder goes, an unknown id is E_ARG.
    let v = e.ok(&["library", "remove", &id.to_string()]);
    assert_eq!(v["folder"], json!(id));
    core.remove_folder(id).unwrap();
    assert_eq!(
        e.ok(&["library", "folders"])["folders"],
        serde_json::to_value(core.folders().unwrap()).unwrap()
    );
    e.fails(&["library", "remove", &id.to_string()], "E_ARG");
    assert_eq!(e.ok(&["library", "query"])["items"], json!([]));
}

/// A 1×1 grey TIFF whose Exif IFD holds DateTimeOriginal `2024:05:06 07:08:09`.
fn tiff_with_capture_time() -> Vec<u8> {
    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        let mut e = Vec::new();
        e.extend(tag.to_le_bytes());
        e.extend(kind.to_le_bytes());
        e.extend(count.to_le_bytes());
        e.extend(value.to_le_bytes());
        e
    }
    // IFD0 at 8 (10 entries, 126 bytes), pixel at 134, Exif IFD at 136 (18 bytes), text at 154.
    let mut t = b"II*\0\x08\0\0\0".to_vec();
    t.extend(10u16.to_le_bytes());
    for (tag, kind, value) in [
        (256u16, 3u16, 1u32),
        (257, 3, 1),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 1),
        (273, 4, 134),
        (277, 3, 1),
        (278, 3, 1),
        (279, 4, 1),
        (34665, 4, 136),
    ] {
        t.extend(entry(tag, kind, 1, value));
    }
    t.extend(0u32.to_le_bytes());
    t.extend([0x80, 0]);
    t.extend(1u16.to_le_bytes());
    t.extend(entry(0x9003, 2, 20, 154));
    t.extend(0u32.to_le_bytes());
    t.extend(b"2024:05:06 07:08:09\0");
    t
}

#[test]
fn s04_a58_photo_exif() {
    let e = Env::new("a58-exif");
    e.fails(&["photo", "exif", "/no/such.ARW"], "E_FILE_UNREADABLE");
    let f = e.root.join("minimal.tif");
    std::fs::write(&f, tiff_with_capture_time()).unwrap();
    let v = e.ok(&["photo", "exif", f.to_str().unwrap()]);
    assert_eq!(
        v["meta"]["captured_at"],
        json!("2024-05-06T07:08:09"),
        "{v}"
    );
    let want = rawflow_core::exif::read(&f).unwrap();
    assert_eq!(v["meta"], serde_json::to_value(want).unwrap());
}

#[test]
fn s04_a78_library_backups_and_restore() {
    let e = Env::new("a78");
    let dir = originals(&e);
    assert_eq!(e.ok(&["library", "backups"])["copies"], json!([]));
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let h = e.lib().ensure_hashed(&dir.join("A.ARW")).unwrap();
    e.lib().set_rating(&h, 2).unwrap();
    // the first command of the day that finds a photo makes the copy, before it does its own work
    e.ok(&["edit", "set", &h, "contrast=20"]);
    e.ok(&["library", "folders"]);
    let v = e.ok(&["library", "backups"]);
    let core = rawflow_core::library::copies(&e.data.join("library")).unwrap();
    assert_eq!(core.len(), 1);
    assert_eq!(v["copies"], serde_json::to_value(&core).unwrap());
    assert_eq!((core[0].photos, core[0].edits), (Some(1), Some(0)));
    let id = core[0].id.as_str();

    // the plan changes nothing; a library that does not open is restored all the same
    let v = e.ok(&["library", "restore", id]);
    assert_eq!(v["command"], json!("library restore plan"));
    assert_eq!((&v["photos_now"], &v["edits_now"]), (&json!(1), &json!(1)));
    let next = v["next"].as_str().unwrap();
    assert_eq!(next, format!("rawflow library restore {id} --apply"));
    let v = e.ok(&["library", "restore", id, "--apply"]);
    assert_eq!(v["command"], json!("library restore apply"));
    let kept = v["kept"].as_str().unwrap();
    assert_eq!(e.lib().history(&h).unwrap().len(), 0, "the edit is gone");
    assert_eq!(e.lib().state(&h).unwrap().rating, 2);
    std::fs::write(e.data.join("library/library.db"), "broken").unwrap();
    e.fails(&["library", "folders"], "E_LIBRARY_IO");
    let v = e.ok(&["library", "restore", kept, "--apply"]);
    assert!(v["damaged"].as_str().unwrap().contains("-damaged.db"));
    assert!(!e.lib().history(&h).unwrap().is_empty(), "and here again");

    e.fails(&["library", "restore", "../library"], "E_ARG");
    std::fs::write(
        e.data.join("library/backups/library-2026-01-01.db"),
        [7u8; 9000],
    )
    .unwrap();
    let v = e.fails(
        &["library", "restore", "library-2026-01-01"],
        "E_LIBRARY_COPY",
    );
    assert!(v["error"].as_str().unwrap().contains("damaged"), "{v}");
}

#[test]
fn s05_a69_versions() {
    let e = Env::new("a69-versions");
    let dir = originals(&e);
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let f = dir.join("A.ARW");
    let a = f.to_str().unwrap();
    let v = e.ok(&["versions", "list", a]);
    assert_eq!(v["command"], json!("versions list"));
    assert_eq!(v["open"], json!(1));
    assert_eq!(v["versions"], json!([{ "slot": 1, "name": "Version 1" }]));
    let v = e.ok(&["versions", "add", a, "--name", "B&W"]);
    assert_eq!((&v["open"], &v["changed"]), (&json!(2), &json!(true)));
    e.ok(&["edit", "set", a, "contrast=20"]);
    let v = e.ok(&["versions", "switch", a, "1"]);
    assert_eq!((&v["open"], &v["changed"]), (&json!(1), &json!(true)));
    let v = e.ok(&["versions", "rename", a, "1", "Colour"]);
    assert_eq!(v["versions"][0]["name"], json!("Colour"));
    let v = e.ok(&["versions", "copy-from", a, "2"]);
    assert_eq!(v["changed"], json!(true));
    let v = e.ok(&["versions", "duplicate", a, "2"]);
    assert_eq!(v["open"], json!(3));
    let d = e.root.join("d");
    std::fs::create_dir_all(&d).unwrap();
    let d = d.to_str().unwrap();
    let v = e.ok(&["export", a, "--dest", d, "--plan", "--every-version"]);
    assert_eq!(v["plan"]["items"].as_array().unwrap().len(), 3, "{v}");
    e.ok(&["versions", "delete", a, "3"]);
    e.ok(&["versions", "delete", a, "2"]);
    e.fails(&["versions", "delete", a, "1"], "E_VERSION_LAST");
    e.fails(&["versions", "switch", a, "9"], "E_ARG");
}

#[test]
fn s04_a66_info_get_and_set() {
    let e = Env::new("a66-info");
    let dir = originals(&e);
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let f = dir.join("A.ARW");
    let h = e.lib().ensure_hashed(&f).unwrap();
    let f = f.to_str().unwrap();
    let empty = serde_json::to_value(PhotoInfo::default()).unwrap();
    assert_eq!(e.ok(&["info", "get", f])["info"], empty);
    let v = e.ok(&[
        "info",
        "set",
        f,
        "--title",
        "T",
        "--keyword",
        "a",
        "--keyword",
        "b",
    ]);
    assert_eq!((&v["command"], &v["hash"]), (&json!("info set"), &json!(h)));
    // by hash; a field left out keeps its value, "" empties it
    e.ok(&["info", "set", &h, "--title", "", "--creator", "Me"]);
    let v = e.ok(&["info", "get", &h]);
    let want = PhotoInfo {
        keywords: vec!["a".into(), "b".into()],
        creator: "Me".into(),
        ..PhotoInfo::default()
    };
    assert_eq!(v["info"], serde_json::to_value(&want).unwrap());
    assert_eq!(e.lib().info_get(&h).unwrap(), want);
    e.fails(&["info", "set", &h, "--title", &"x".repeat(201)], "E_ARG");
    let v = e.ok(&["info", "set", &h, "--keyword", "", "--creator", ""]);
    assert_eq!(v["info"], empty);
}

// ---------- S08 ----------

#[test]
fn s08_a32_export_flags_map_to_the_settings() {
    let e = Env::new("a32");
    let dir = originals(&e);
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let (a, b) = (dir.join("A.ARW"), dir.join("B.ARW"));
    let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
    let dest = e.root.join("d");
    std::fs::create_dir_all(&dest).unwrap();
    let d = dest.to_str().unwrap();

    // `--plan` prints the plan and writes nothing; the envelope names the command.
    let v = e.ok(&["export", a, b, "--dest", d, "--plan"]);
    assert_eq!(v["command"], json!("export"));
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
    let items = v["plan"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{v}");
    assert!(
        items[0]["target_path"].as_str().unwrap().ends_with("A.jpg"),
        "{v}"
    );

    // The flags give the settings of the struct.
    let v = e.ok(&[
        "export",
        a,
        b,
        "--dest",
        d,
        "--plan",
        "--all",
        "--quality",
        "80",
        "--long-edge",
        "2000",
        "--name",
        "{seq}-{name}",
        "--metadata",
        "no-gps",
        "--jobs",
        "2",
    ]);
    let want = ExportSettings {
        dest: dest.clone(),
        quality: 80,
        resize: Resize::LongEdge(2000),
        name: "{seq}-{name}".into(),
        metadata: MetadataMode::NoGps,
        scope: Scope::All,
        jobs: 2,
        ..Default::default()
    };
    assert_eq!(v["plan"]["settings"], serde_json::to_value(&want).unwrap());
    assert!(v["plan"]["items"][0]["target_path"]
        .as_str()
        .unwrap()
        .ends_with("0001-A.jpg"));
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);

    // `--out` is `--dest`, `--size` is `--long-edge`.
    let v = e.ok(&["export", a, "--out", d, "--size", "1000", "--plan"]);
    assert_eq!(v["plan"]["settings"]["resize"], json!({ "LongEdge": 1000 }));
    assert_eq!(v["plan"]["settings"]["dest"], json!(d));

    // No folder given and none remembered.
    e.fails(&["export", a, "--plan"], "E_EXPORT_DEST");
    e.fails(&["export", a, "--dest", a, "--plan"], "E_EXPORT_DEST");
    e.fails(&["export", a, "--dest", d, "--out", b, "--plan"], "E_ARG");
    // v1 made the folder an explicit `--out` named: a plan says it will, a run does it.
    let fresh_dir = e.root.join("not/yet");
    let f = fresh_dir.to_str().unwrap();
    let v = e.ok(&["export", a, "--out", f, "--plan"]);
    assert_eq!(v["will_create"], json!(true), "{v}");
    assert!(!fresh_dir.exists(), "--plan writes nothing");
    let v = e.ok(&["export", a, "--dest", d, "--plan"]);
    assert_eq!(v["will_create"], json!(false), "{v}");
    let (_, v) = e.rf(&["export", a, "--out", f]);
    assert_eq!(v["command"], json!("export"));
    assert!(fresh_dir.is_dir(), "{v}");
    // Numbers: too large for the type, or out of the core's range.
    e.fails(
        &["export", a, "--dest", d, "--plan", "--jobs", "300"],
        "E_ARG",
    );
    e.fails(
        &["export", a, "--dest", d, "--plan", "--quality", "-5"],
        "E_ARG",
    );
    e.fails(
        &["export", a, "--dest", d, "--plan", "--quality", "101"],
        "E_EXPORT_SETTING",
    );
    e.fails(
        &["export", a, "--dest", d, "--plan", "--metadata", "some"],
        "E_EXPORT_SETTING",
    );

    // A v1 shoot invocation with neither `--out` nor `--dest`: `~/Pictures/rawflow/Exports/<shoot>`,
    // with `HOME` in the temp dir.
    // `--plan` writes nothing: the folder that is not there yet is reported as to be created.
    let home_dest = e.home.join("Pictures/rawflow/Exports/s");
    let v = e.ok(&["--shoot", "s", "export", a, "--plan"]);
    assert_eq!(v["will_create"], json!(true), "{v}");
    assert!(!home_dest.exists(), "--plan writes nothing");
    // The run makes it, as v1 did (the fake RAW itself cannot be rendered).
    let (_, v) = e.rf(&["--shoot", "s", "export", a]);
    assert_eq!(v["command"], json!("export"));
    assert!(home_dest.is_dir(), "{v}");
    let v = e.ok(&["--shoot", "s", "export", a, "--plan"]);
    assert_eq!(
        v["plan"]["settings"]["dest"],
        json!(home_dest.to_str().unwrap())
    );
    assert!(e.home.join("Pictures/rawflow").starts_with(&e.root));
}

#[test]
fn s08_a51_formats() {
    let e = Env::new("a51");
    let dir = originals(&e);
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let a = dir.join("A.ARW");
    let a = a.to_str().unwrap();
    let dest = e.root.join("d");
    std::fs::create_dir_all(&dest).unwrap();
    let d = dest.to_str().unwrap();

    e.fails(
        &["export", a, "--dest", d, "--plan", "--format", "webp"],
        "E_EXPORT_SETTING",
    );
    e.fails(
        &["export", a, "--dest", d, "--plan", "--format", "tiff8"],
        "E_EXPORT_SETTING",
    );
    let target = |v: &Value| {
        v["plan"]["items"][0]["target_path"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let v = e.ok(&["export", a, "--dest", d, "--plan", "--format", "tiff16"]);
    assert!(target(&v).ends_with("A.tif"), "{v}");
    let v = e.ok(&["export", a, "--dest", d, "--plan", "--format", "png16"]);
    assert!(target(&v).ends_with("A.png"), "{v}");
    let v = e.ok(&["export", a, "--dest", d, "--plan"]);
    assert!(target(&v).ends_with("A.jpg"), "{v}");
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
}

// ---------- fix-up round 2 ----------

impl Env {
    /// A v1 shoot `name` of `n` fake ARWs whose bytes differ from every other shoot's.
    fn shoot_named(&self, name: &str, n: u8, seed: u8) {
        let card = self.root.join(format!("card-{name}"));
        std::fs::create_dir_all(&card).unwrap();
        for k in 1..=n {
            write_rand(
                &card.join(format!("DSC0000{k}.ARW")),
                40_000,
                seed.wrapping_add(k),
            );
        }
        self.ok(&["--shoot", name, "import", card.to_str().unwrap()]);
    }
}

fn plan_hashes(v: &Value) -> Vec<String> {
    let mut h: Vec<String> = v["plan"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["hash"].as_str().unwrap().to_string())
        .collect();
    h.sort();
    h
}

#[test]
fn s01_a34_no_ids_means_the_chosen_shoots_photos() {
    let e = Env::new("shoots");
    e.shoot_named("s", 2, 1);
    e.shoot_named("t", 2, 101);
    let mut s = vec![e.hash("s/DSC00001"), e.hash("s/DSC00002")];
    let mut t = vec![e.hash("t/DSC00001"), e.hash("t/DSC00002")];
    s.sort();
    t.sort();
    let dest = e.root.join("d");
    std::fs::create_dir_all(&dest).unwrap();
    let d = dest.to_str().unwrap();

    // export with no ids: only the chosen shoot (the most recent one without `--shoot`)
    let v = e.ok(&["--shoot", "s", "export", "--dest", d, "--plan"]);
    assert_eq!(plan_hashes(&v), s, "{v}");
    let v = e.ok(&["export", "--dest", d, "--plan"]);
    assert_eq!(plan_hashes(&v), t, "{v}");
    // rejects stay out
    e.ok(&["--shoot", "s", "cull", "set", "DSC00002", "reject"]);
    let v = e.ok(&["--shoot", "s", "export", "--dest", d, "--plan"]);
    assert_eq!(plan_hashes(&v), vec![e.hash("s/DSC00001")], "{v}");
    e.fails(
        &["--shoot", "nope", "export", "--dest", d, "--plan"],
        "E_ARG",
    );

    // look auto with no ids: the same photos (fake RAWs cannot be decoded, so they fail by id)
    let failed_ids = |v: &Value| -> Vec<String> {
        let mut f: Vec<String> = v["failed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_str().unwrap().to_string())
            .collect();
        f.sort();
        f
    };
    if sample_arw().is_none() {
        let (code, v) = e.rf(&["--shoot", "s", "look", "auto", "--no-clip"]);
        assert_eq!((code, failed_ids(&v)), (3, s.clone()), "{v}");
        let (code, v) = e.rf(&["look", "auto", "--no-clip"]);
        assert_eq!((code, failed_ids(&v)), (3, t), "{v}");
    }
}

#[test]
fn s01_a34_look_auto_records_a_look_equal_to_the_document() {
    let Some(sample) = sample_arw() else {
        eprintln!("SKIP: RAWFLOW_SAMPLES unset");
        return;
    };
    let e = Env::new("auto-equal");
    e.shoot(1, Some(&sample));
    let h = e.hash("s/DSC00001");
    let (code, v) = e.rf(&["look", "auto", "s/DSC00001", "--no-clip"]);
    assert_eq!((code, &v["decided"]), (0, &json!(1)), "{v}");
    let st = state_json(&e.lib(), &h);
    assert_eq!(st["look_source"], json!("auto"), "{st}");
    let reason = st["reason"].as_str().unwrap().to_string();
    let rev = st["rev_edit"].clone();
    // a hand-made look that changes nothing in the document...
    let lib = e.lib();
    let StateDoc::Current(doc) = lib.state(&h).unwrap().document else {
        panic!("not readable");
    };
    lib.commit(
        &h,
        &doc,
        rawflow_core::library::Origin::Preset,
        Some("by hand"),
    )
    .unwrap();
    assert_eq!(state_json(&lib, &h)["look_source"], json!("manual"));
    // ...and `look auto --force` decides the same document again: still recorded as auto
    let (code, v) = e.rf(&["look", "auto", "s/DSC00001", "--no-clip", "--force"]);
    assert_eq!((code, &v["decided"]), (0, &json!(1)), "{v}");
    let st = state_json(&e.lib(), &h);
    assert_eq!(st["look_source"], json!("auto"), "{st}");
    assert_eq!(st["reason"], json!(reason));
    assert_eq!(st["rev_edit"], rev, "no revision for an unchanged document");
    // without --force the manual look is left alone
    lib.commit(
        &h,
        &doc,
        rawflow_core::library::Origin::Preset,
        Some("by hand"),
    )
    .unwrap();
    let (_, v) = e.rf(&["look", "auto", "s/DSC00001", "--no-clip"]);
    assert_eq!(
        (&v["decided"], &v["skipped_manual"]),
        (&json!(0), &json!(1))
    );
    // one bad photo does not stop the run
    let (code, v) = e.rf(&["look", "auto", "s/DSC00001", &"b".repeat(64), "--no-clip"]);
    assert_eq!(code, 1, "an unknown photo is refused before the run: {v}");
}

#[test]
fn s01_a34_look_set_after_migration_reaches_the_library() {
    let e = Env::new("look-set");
    e.shoot(2, None);
    let h = e.hash("s/DSC00001");
    let dest = e.root.join("d");
    std::fs::create_dir_all(&dest).unwrap();
    let d = dest.to_str().unwrap();
    let edit_hash = |v: &Value| v["plan"]["items"][0]["edit_hash"].clone();
    let before = edit_hash(&e.ok(&["export", "s/DSC00001", "--dest", d, "--plan"]));

    let v = e.ok(&[
        "look",
        "set",
        "s/DSC00001",
        "s/DSC00002",
        "night-city",
        "--strength",
        "0.5",
    ]);
    assert_eq!(v["command"], json!("look set"));
    let st = state_json(&e.lib(), &h);
    assert_eq!(st["look_source"], json!("manual"), "{st}");
    assert_eq!(st["reason"], json!("Night City — chosen by you"), "{st}");
    let doc = &st["document"]["Current"];
    assert!(
        doc["preset"].as_str().unwrap().starts_with("night-city@"),
        "{doc}"
    );
    assert_eq!(doc["strength"], json!(0.5));
    assert_eq!(e.ok(&["photo", "show", &h])["state"], st);
    let after = edit_hash(&e.ok(&["export", "s/DSC00001", "--dest", d, "--plan"]));
    assert_ne!(before, after, "the export sees the look");
    // checked before anything is written
    e.fails(
        &["look", "set", "s/DSC00001", "no-such-look"],
        "E_PRESET_MISSING",
    );
    e.fails(
        &[
            "look",
            "set",
            "s/DSC00001",
            "true-natural",
            "--strength",
            "9",
        ],
        "E_ARG",
    );
    assert_eq!(state_json(&e.lib(), &h), st);
    // the same look again changes no document but stays recorded
    e.ok(&[
        "look",
        "set",
        "s/DSC00001",
        "night-city",
        "--strength",
        "0.5",
    ]);
    assert_eq!(state_json(&e.lib(), &h)["look_source"], json!("manual"));
}

#[test]
fn s01_a34_render_reads_the_library() {
    let Some(sample) = sample_arw() else {
        eprintln!("SKIP: RAWFLOW_SAMPLES unset");
        return;
    };
    let e = Env::new("render");
    e.shoot(1, Some(&sample));
    let out = e.root.join("r.jpg");
    let o = out.to_str().unwrap();
    e.ok(&["edit", "set", "s/DSC00001", "exposure_ev=0.5"]);
    e.ok(&["render", "s/DSC00001", "--out", o, "--size", "256"]);
    let a = std::fs::read(&out).unwrap();
    e.ok(&["edit", "set", "s/DSC00001", "exposure_ev=-0.5"]);
    e.ok(&["render", "s/DSC00001", "--out", o, "--size", "256"]);
    assert_ne!(a, std::fs::read(&out).unwrap(), "the new edit is drawn");
}

// ---------- S05 ----------

#[test]
fn s05_a36_edit_paste_and_history_wrappers() {
    let e = Env::new("s05a36");
    e.shoot(3, None);
    let (a, b, c) = (
        e.hash("s/DSC00001"),
        e.hash("s/DSC00002"),
        e.hash("s/DSC00003"),
    );
    e.ok(&["edit", "set", &a, "contrast=20", "temp=5", "clarity=10"]);

    // one `paste_batch` call: the JSON is the BatchReport the core gives
    let v = e.ok(&[
        "edit", "paste", "--from", &a, "--groups", "light,wb", &b, &c,
    ]);
    assert_eq!(v["command"], json!("edit paste"));
    let lib = e.lib();
    let seq = |h: &str| lib.history(h).unwrap()[0].seq;
    assert_eq!(v["changed"], json!([[b, seq(&b)], [c, seq(&c)]]));
    assert_eq!(v["unchanged"], json!([]));
    assert_eq!(v["skipped"], json!([]));
    assert_eq!(v["cancelled"], json!(false));
    assert_eq!(lib.history(&b).unwrap()[0].origin, "paste");
    // only the chosen groups moved: light and wb arrived, detail did not
    let StateDoc::Current(doc) = lib.state(&b).unwrap().document else {
        panic!("not a current document");
    };
    let now = serde_json::to_value(&doc).unwrap();
    assert_eq!(
        now["ops"][0]["basic"],
        json!({ "temp": 5.0, "contrast": 20.0 })
    );
    assert_eq!(now["ops"].as_array().unwrap().len(), 1, "{now}");
    // a second run changes nothing, and prints what the core call prints for it
    let again = e.ok(&[
        "edit", "paste", "--from", &a, "--groups", "light,wb", &b, &c,
    ]);
    let source = lib.state(&a).unwrap();
    let StateDoc::Current(source) = source.document else {
        panic!("not a current document");
    };
    let groups = [
        rawflow_core::edit::Group::Light,
        rawflow_core::edit::Group::Wb,
    ];
    let targets = [ItemKey::Hash(b.clone()), ItemKey::Hash(c.clone())];
    let core = rawflow_core::workflow::paste_batch(
        &lib,
        &source,
        Some(&a),
        &groups,
        &targets,
        &|_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    for field in ["changed", "unchanged", "skipped", "cancelled"] {
        assert_eq!(
            again[field],
            serde_json::to_value(&core).unwrap()[field],
            "{field}"
        );
    }
    assert_eq!(again["unchanged"], json!([b, c]));

    // an unknown group is E_ARG and nothing is written
    let before = (lib.state(&b).unwrap(), lib.history(&b).unwrap());
    let v = e.fails(
        &["edit", "paste", "--from", &a, "--groups", "lite", &b],
        "E_ARG",
    );
    assert_eq!(v["command"], json!("edit paste"));
    e.fails(
        &["edit", "paste", "--from", &a, "--groups", "light,", &b],
        "E_ARG",
    );
    assert_eq!((lib.state(&b).unwrap(), lib.history(&b).unwrap()), before);

    // undo, redo, history and restore print the core results
    assert_eq!(e.ok(&["edit", "undo", &b])["changed"], json!(true));
    assert_eq!(e.ok(&["edit", "redo", &b])["changed"], json!(true));
    assert_eq!(e.ok(&["edit", "redo", &b])["changed"], json!(false));
    let listed = e.ok(&["edit", "history", &b]);
    assert_eq!(
        listed["history"],
        serde_json::to_value(lib.history(&b).unwrap()).unwrap()
    );
    let first = lib.history(&b).unwrap().last().unwrap().seq;
    let v = e.ok(&["edit", "restore", &b, &first.to_string()]);
    assert_eq!(v["changed"], json!(true));
    assert_eq!(lib.history(&b).unwrap()[0].origin, "restore");
}

// ---------- S06 presets ----------

/// A schema-2 user preset file `<id>.json` in `dir` with the given `basic.contrast`.
fn write_user_preset(dir: &Path, id: &str, contrast: i64) -> PathBuf {
    let text = json!({
        "schema": 2, "id": id, "name": "Sample Look", "version": "1.0.0",
        "category": "utility",
        "look": { "ops": [ { "basic": { "contrast": contrast } } ] },
        "attribution": {
            "authors": [ { "name": "Test Author", "role": "creator" } ],
            "license": "CC0-1.0", "verified": true
        }
    });
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(format!("{id}.json"));
    std::fs::write(&p, serde_json::to_vec_pretty(&text).unwrap()).unwrap();
    p
}

fn user_preset_files(e: &Env) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(e.data.join("presets"))
        .map(|rd| {
            rd.flatten()
                .map(|f| f.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".json"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn s06_a49_validate_names_the_file_and_the_field() {
    let e = Env::new("s06a49");
    let bad_dir = e.root.join("bad");
    let bad = write_user_preset(&bad_dir, "too-contrasty", 101);
    let (code, v) = e.rf(&["presets", "validate", bad_dir.to_str().unwrap()]);
    assert_ne!(code, 0, "{v}");
    assert_eq!(v["invalid"], json!(1), "{v}");
    let msgs = v["files"][bad.display().to_string()].to_string();
    assert!(msgs.contains("look.ops[0].basic.contrast"), "{v}");

    // schema 1 and schema 2 files side by side, and the bundled presets, are valid
    let mixed = e.root.join("mixed");
    write_user_preset(&mixed, "fine-look", 10);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/presets");
    for f in ["every-field-v1.json", "every-field.cube"] {
        std::fs::copy(fixtures.join(f), mixed.join(f)).unwrap();
    }
    let v = e.ok(&["presets", "validate", mixed.to_str().unwrap()]);
    assert_eq!(v["invalid"], json!(0), "{v}");
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
    let v = e.ok(&["presets", "validate", bundled.to_str().unwrap()]);
    assert_eq!(v["invalid"], json!(0), "{v}");
}

#[test]
fn s06_a50_export_code_file_and_qr_read_back() {
    let a = Env::new("s06a50a");
    let src = write_user_preset(&a.root.join("src"), "round-trip", 12);
    a.ok(&["presets", "import", src.to_str().unwrap(), "--yes"]);
    let installed = std::fs::read(a.data.join("presets/round-trip.json")).unwrap();

    // --code: the code installs an equal preset in a fresh library
    let code = a.ok(&["presets", "export", "round-trip", "--code"])["share_code"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(code.starts_with("RF"), "{code}");
    let b = Env::new("s06a50b");
    let v = b.ok(&["presets", "import", &code, "--yes"]);
    assert_eq!(
        v["installed"],
        json!({ "Installed": { "id": "round-trip" } })
    );
    assert_eq!(
        std::fs::read(b.data.join("presets/round-trip.json")).unwrap(),
        installed
    );

    // --file and --qr: written once, never overwritten, read back by import --yes
    let file = a.root.join("out.rfpreset");
    a.ok(&[
        "presets",
        "export",
        "round-trip",
        "--file",
        file.to_str().unwrap(),
    ]);
    a.fails(
        &[
            "presets",
            "export",
            "round-trip",
            "--file",
            file.to_str().unwrap(),
        ],
        "E_PRESET_IO",
    );
    let qr = a.root.join("out.png");
    a.ok(&[
        "presets",
        "export",
        "round-trip",
        "--qr",
        qr.to_str().unwrap(),
    ]);
    let from_qr = rawflow_core::share::from_qr_image(&std::fs::read(&qr).unwrap()).unwrap();
    assert_eq!(from_qr.id, "round-trip");
    for (tag, path) in [("s06a50c", &file), ("s06a50d", &qr)] {
        let c = Env::new(tag);
        c.ok(&["presets", "import", path.to_str().unwrap(), "--yes"]);
        assert_eq!(
            std::fs::read(c.data.join("presets/round-trip.json")).unwrap(),
            installed,
            "{tag}"
        );
    }
}

#[test]
fn s06_a64_import_installs_only_with_yes() {
    let e = Env::new("s06a64");
    let src = write_user_preset(&e.root.join("src"), "credited", 5);
    let v = e.ok(&["presets", "import", src.to_str().unwrap()]);
    assert_eq!(v["credit"]["name"], json!("Sample Look"), "{v}");
    assert_eq!(v["credit"]["verified"], json!("Not verified"), "{v}");
    assert_eq!(v["installed"], json!(false));
    assert!(user_preset_files(&e).is_empty());

    let v = e.ok(&["presets", "import", src.to_str().unwrap(), "--yes"]);
    assert_eq!(v["installed"], json!({ "Installed": { "id": "credited" } }));
    assert_eq!(user_preset_files(&e), ["credited.json"]);
    let v = e.ok(&["presets", "import", src.to_str().unwrap(), "--yes"]);
    assert_eq!(
        v["installed"],
        json!({ "AlreadyInstalled": { "id": "credited" } })
    );
}

#[test]
fn s06_a65_list_rows_have_exactly_the_named_fields() {
    let e = Env::new("s06a65");
    let src = write_user_preset(&e.root.join("src"), "listed", 5);
    e.ok(&["presets", "import", src.to_str().unwrap(), "--yes"]);
    let v = e.ok(&["presets", "list"]);
    let rows = v["presets"].as_array().unwrap();
    for r in rows {
        let mut keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(
            keys,
            ["builtin", "category", "has_lut", "id", "name", "version"],
            "{r}"
        );
    }
    let find = |id: &str| rows.iter().find(|r| r["id"] == json!(id)).cloned();
    assert_eq!(find("true-natural").unwrap()["builtin"], json!(true));
    let user = find("listed").unwrap();
    assert_eq!(
        (&user["builtin"], &user["has_lut"], &user["version"]),
        (&json!(false), &json!(false), &json!("1.0.0"))
    );
}

#[test]
fn s06_a80_import_takes_a_path_then_a_code_and_names_its_errors() {
    let a = Env::new("s06a80a");
    let src = write_user_preset(&a.root.join("src"), "by-path", 5);
    let v = a.ok(&["presets", "import", src.to_str().unwrap(), "--yes"]);
    assert_eq!(v["installed"], json!({ "Installed": { "id": "by-path" } }));

    let code = a.ok(&["presets", "export", "by-path", "--code"])["share_code"]
        .as_str()
        .unwrap()
        .to_string();
    let b = Env::new("s06a80b");
    let v = b.ok(&["presets", "import", &code, "--yes"]);
    assert_eq!(v["installed"], json!({ "Installed": { "id": "by-path" } }));

    let v = a.fails(&["presets", "import", "nothing"], "E_PRESET_IO");
    assert_eq!(v["detail"]["cause"], json!("No such file."), "{v}");
    let v = a.fails(&["presets", "export", "nope", "--code"], "E_PRESET_UNKNOWN");
    assert_eq!(v["detail"]["id"], json!("nope"), "{v}");
}

/// S13 §3.6 CLI line: `trips plan | import | rename | merge [--apply]` print the core's JSON.
#[test]
fn s13_trips_commands_print_the_core_results() {
    let e = Env::new("trips");
    let card = e.root.join("card");
    std::fs::create_dir_all(&card).unwrap();
    let at = |name: &str, seed: u8, day: u64| {
        let f = card.join(name);
        write_rand(&f, 1_000, seed);
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 86_400 + 43_200);
        std::fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(t)
            .unwrap();
    };
    at("DSC00001.ARW", 1, 20_697); // 2026-09-01
    at("DSC00002.ARW", 2, 20_710); // 2026-09-14
    let c = card.to_str().unwrap();
    let v = e.ok(&["trips", "plan", c]);
    assert_eq!(v["command"], json!("trips plan"));
    let names: Vec<&str> = v["trips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["2026-09-01", "2026-09-14"]);
    assert_eq!(v["default_root"], json!(e.home.join("Pictures/rawflow")));

    let root = e.root.join("photos");
    let r = root.to_str().unwrap();
    e.fails(
        &["trips", "import", c, "--root", r, "--trip", "2026-09-01=A"],
        "E_ARG",
    );
    let v = e.ok(&[
        "trips",
        "import",
        c,
        "--root",
        r,
        "--trip",
        "2026-09-01..2026-09-01=A",
        "--trip",
        "2026-09-14..2026-09-14=B",
    ]);
    assert_eq!(v["trips"][0]["report"]["imported"], json!(1));
    assert!(root.join("A/DSC00001.ARW").exists() && root.join("B/DSC00002.ARW").exists());

    e.fails(&["trips", "rename", "A", "B"], "E_TRIP_EXISTS");
    let v = e.ok(&["trips", "rename", "A", "Lisbon"]);
    assert_eq!(v["name"], json!("Lisbon"));
    assert!(root.join("Lisbon/DSC00001.ARW").exists());
    let v = e.ok(&["trips", "merge", "B", "Lisbon"]);
    assert_eq!(
        (v["files"].clone(), v["resume"].clone()),
        (json!(["DSC00002.ARW"]), json!(false))
    );
    assert!(root.join("B").exists(), "the plan moves nothing");
    let v = e.ok(&["trips", "merge", "B", "Lisbon", "--apply"]);
    assert_eq!(v["moved"], json!(1));
    assert!(!root.join("B").exists() && root.join("Lisbon/DSC00002.ARW").exists());
    e.fails(&["trips", "merge", "B", "Lisbon"], "E_TRIP_UNKNOWN");

    // S13 §3.8-3.11: status, a backup in the log, a check and a restore
    let v = e.ok(&["trips", "status", "Lisbon"]);
    assert_eq!(
        (v["photos"].clone(), v["next"].clone()),
        (json!(2), json!("cull"))
    );
    let v = e.ok(&["trips", "status"]);
    assert_eq!(v["trips"][0]["status"]["trip"], json!("Lisbon"));
    let folder = v["trips"][0]["folder"].to_string();
    let v = e.ok(&["trips", "status", "--folder", &folder]);
    assert_eq!(v["trip"], json!("Lisbon"));
    let scans = e.root.join("scans");
    std::fs::create_dir_all(&scans).unwrap();
    let id = e.lib().add_folder(&scans).unwrap().to_string();
    let to = scans.join("out");
    let args = ["backup", "--folder", &id, "--local", to.to_str().unwrap()];
    e.fails(&args, "E_IPC_ARG");
    e.ok(&[&args[..], &["--no-raws", "--exports"]].concat());
    let (to, back) = (e.root.join("backup"), e.root.join("back"));
    let (to, back) = (to.to_str().unwrap(), back.to_str().unwrap());
    let v = e.ok(&[
        "--shoot",
        "Lisbon",
        "backup",
        "--local",
        to,
        "--edits",
        "--exports",
    ]);
    assert_eq!(
        (v["verified"].clone(), v["edits"].clone()),
        (json!(2), json!(0))
    );
    let run = v["runs"][0].to_string();
    let v = e.ok(&["backup", "runs"]);
    assert_eq!(v["runs"][0]["id"].to_string(), run);
    assert_eq!(
        v["runs"][0]["dest"],
        json!({ "kind": "local", "value": to })
    );
    let v = e.ok(&["backup", "check", &run]);
    assert_eq!(v["runs"][0]["state"], json!("verified"));
    let v = e.ok(&["backup", "restore", &run, "--to", back, "--plan"]);
    assert_eq!(
        (v["command"].clone(), v["raws"].clone()),
        (json!("backup restore plan"), json!(2))
    );
    assert!(!Path::new(back).exists(), "the plan copies nothing");
    let v = e.ok(&["backup", "restore", "--apply", v["id"].as_str().unwrap()]);
    assert_eq!(
        (v["copied"].clone(), v["failed"].clone()),
        (json!(2), json!([]))
    );
    assert!(Path::new(back).join("Lisbon/DSC00001.ARW").exists());
    std::fs::remove_dir_all(to).unwrap();
    let (code, v) = e.rf(&["backup", "check"]);
    assert_eq!(
        (code, v["runs"][0]["state"].clone()),
        (3, json!("unreachable"))
    );
}

/// S05-A76: `edit local` makes the core's edits and stores them.
#[test]
fn s05_a76_edit_local() {
    let e = Env::new("local");
    let dir = e.root.join("pngs");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("grey.png");
    image::RgbImage::from_pixel(120, 80, image::Rgb([120, 120, 120]))
        .save(&file)
        .unwrap();
    let folder = e.ok(&["library", "add", dir.to_str().unwrap()])["folder"].to_string();
    e.ok(&["library", "scan", &folder]);
    e.ok(&["library", "hash"]);
    let h = e.hash(file.to_str().unwrap());
    let line = |args: &str| -> Vec<String> {
        let all = format!("edit local {h} {args}");
        all.split(' ').map(String::from).collect()
    };
    let ok = |args: &str| e.ok(&line(args).iter().map(String::as_str).collect::<Vec<_>>());
    let no = |args: &str, code| {
        e.fails(
            &line(args).iter().map(String::as_str).collect::<Vec<_>>(),
            code,
        )
    };

    let v = ok("add linear");
    assert_eq!(
        (&v["command"], &v["changed"]),
        (&json!("edit local"), &json!(true))
    );
    let shape = &v["masks"][0]["parts"][0]["shape"]["linear"];
    assert_eq!(
        shape,
        &json!({ "x0": 0.5, "y0": 0.0, "x1": 0.5, "y1": 0.5 })
    );
    ok("add radial --to 0 --subtract");
    ok("set 0 exposure_ev=-1 amount=0.8 invert=true luma=0.2,0.4,1,1 colour=210,30,15 y1=0.4");
    ok("set 0 --part 1 feather=0.25 colour=none");
    let v = ok("list");
    let m = &v["masks"][0];
    assert_eq!(m["parts"][0]["shape"]["linear"]["y1"], json!(0.4));
    assert_eq!(m["parts"][1]["op"], json!("subtract"));
    assert_eq!(m["parts"][1]["shape"]["radial"]["feather"], json!(0.25));
    assert_eq!(m["range"], json!({ "luma": [0.2, 0.4, 1.0, 1.0] }));
    assert_eq!((&m["amount"], &m["invert"]), (&json!(0.8), &json!(true)));
    assert_eq!(m["adjust"], json!({ "exposure_ev": -1.0 }));
    assert_eq!(
        v["room"],
        json!({ "masks": 7, "parts": 0, "strokes": 400, "points": 8000 })
    );
    let StateDoc::Current(doc) = e.lib().state(&h).unwrap().document else {
        panic!("not a current document");
    };
    assert_eq!(serde_json::to_value(doc.masks()).unwrap(), v["masks"]);

    let v = ok("paint --r 0.05 0.1,0.1 0.9,0.9");
    assert_eq!((&v["mask"], &v["part"]), (&json!(1), &json!(0)));
    assert_eq!(
        ok("paint --mask 1 --erase 0.5,0.5")["room"]["strokes"],
        json!(398)
    );
    assert_eq!(ok("unpaint 1")["room"]["strokes"], json!(399));
    assert_eq!(ok("duplicate 0")["mask"], json!(1));
    assert_eq!(ok("reset 1")["masks"][1]["adjust"], json!(null));
    assert_eq!(
        ok("remove 0 --part 1")["masks"][0]["parts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(ok("remove 1")["masks"].as_array().unwrap().len(), 2);
    let sky = ok("add sky");
    assert!(sky["masks"][2]["range"]["luma"].is_array());
    let people = ok("add people");
    assert!(people["masks"][3]["parts"][0]["shape"]["subject"]["model"].is_string());
    for _ in 4..8 {
        ok("duplicate 0");
    }
    let full = no("duplicate 0", "E_MASK_LIMIT");
    assert_eq!(
        full["error"],
        json!("A photo can have 8 masks. Delete one to add another.")
    );
    for args in [
        "add linear --to 9",
        "remove 8",
        "set 0 warmth=1",
        "set 0 rx=0.1",
        "set 0 luma=1,2",
        "set 0 off=maybe",
        "set 0 tint",
        "paint --mask 0 0.5",
        "unpaint 0",
    ] {
        no(args, "E_ARG");
    }
    no("set 0 exposure_ev=-9", "E_DOC_INVALID");
    // A list of values is all or nothing.
    no("set 0 tint=5 warmth=1", "E_ARG");
    assert_eq!(
        ok("list")["masks"][0]["adjust"],
        json!({ "exposure_ev": -1.0 })
    );
    assert_eq!(ok("clear")["masks"], json!([]));
    assert_eq!(ok("clear")["changed"], json!(false));
    std::fs::remove_file(&file).unwrap();
    no("add linear", "E_FILE_UNREADABLE");
}

#[test]
fn s01_a40_edit_retouch_wrappers() {
    let e = Env::new("retouch");
    e.shoot(1, None);
    let h = e.hash("s/DSC00001");
    let retouch = |args: &[&str]| -> Vec<String> {
        ["edit", "retouch", &h]
            .iter()
            .chain(args)
            .map(|a| a.to_string())
            .collect()
    };
    let ok = |args: &[&str]| {
        let v = retouch(args);
        e.ok(&v.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let heal = [
        "add", "--kind", "heal", "--x", "0.4", "--y", "0.3", "--r", "0.01", "--sx", "0.5", "--sy",
        "0.3",
    ];
    let v = ok(&heal);
    assert_eq!(v["command"], json!("edit retouch"));
    assert_eq!(v["changed"], json!(true));
    let eye = [
        "add", "--kind", "red-eye", "--x", "0.6", "--y", "0.3", "--r", "0.02",
    ];
    ok(&eye);
    let v = ok(&["list"]);
    assert_eq!(
        v["spots"],
        json!([
            { "kind": "heal", "x": 0.4, "y": 0.3, "r": 0.01, "feather": 0.5, "sx": 0.5, "sy": 0.3 },
            { "kind": "red_eye", "x": 0.6, "y": 0.3, "r": 0.02, "feather": 0.5 },
        ])
    );
    let StateDoc::Current(doc) = e.lib().state(&h).unwrap().document else {
        panic!("not a current document");
    };
    assert_eq!(serde_json::to_value(doc.spots()).unwrap(), v["spots"]);
    e.fails(&["edit", "retouch", &h, "remove", "2"], "E_ARG");
    let bad = e.fails(
        &[
            "edit", "retouch", &h, "add", "--kind", "red-eye", "--x", "2", "--y", "0", "--r", "0.1",
        ],
        "E_DOC_INVALID",
    );
    assert_eq!(bad["detail"]["path"], json!("retouch.spots[2].x"));
    assert_eq!(ok(&["remove", "0"])["spots"][0]["kind"], json!("red_eye"));
    assert_eq!(ok(&["clear"])["spots"], json!([]));
    assert_eq!(ok(&["clear"])["changed"], json!(false));

    // A heal without a source reads the photo (a PNG in an added folder) and picks one.
    let dir = e.root.join("pngs");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("grey.png");
    image::RgbImage::from_pixel(120, 80, image::Rgb([120, 120, 120]))
        .save(&file)
        .unwrap();
    let folder = e.ok(&["library", "add", dir.to_str().unwrap()])["folder"].to_string();
    e.ok(&["library", "scan", &folder]);
    e.ok(&["library", "hash"]);
    let photo = e.hash(file.to_str().unwrap());
    let pick = |x| {
        [
            "edit", "retouch", &photo, "add", "--kind", "heal", "--x", x, "--y", "0.5", "--r",
            "0.05",
        ]
    };
    let mut clone = pick("0.5");
    clone[5] = "clone";
    let v = e.ok(&clone);
    let s = &v["spots"][0];
    assert_eq!(s["kind"], json!("clone"));
    assert!(s["sx"].is_f64() && s["sy"].is_f64(), "{v}");
    e.ok(&["edit", "retouch", &photo, "clear"]);
    let v = e.ok(&pick("0.5"));
    let s = &v["spots"][0];
    assert!(s["sx"].is_f64() && s["sy"].is_f64(), "{v}");
    // The error names the new spot, not the one already there; without the file it has a code.
    let bad = e.fails(&pick("2"), "E_DOC_INVALID");
    assert_eq!(bad["detail"]["path"], json!("retouch.spots[1].x"));
    std::fs::remove_file(&file).unwrap();
    e.fails(&pick("0.6"), "E_FILE_UNREADABLE");
}

/// S15-E18: `export --preset` uses the app's choices with the preset in their place, and flags still win.
#[test]
fn s15_e18_export_takes_a_preset_by_name() {
    let e = Env::new("s15-preset");
    let dir = originals(&e);
    e.ok(&["library", "add", dir.to_str().unwrap()]);
    let a = dir.join("A.ARW");
    let a = a.to_str().unwrap();
    let dest = e.root.join("d");
    let d = dest.to_str().unwrap();
    let v = e.ok(&[
        "export-presets",
        "save",
        "Oma",
        "--dest",
        d,
        "--quality",
        "70",
        "--metadata",
        "no-gps",
    ]);
    assert_eq!(v["presets"][3]["name"], json!("Oma"));
    e.fails(&["export-presets", "save", "oma"], "E_EXPORT_SETTING");
    e.fails(&["export-presets", "remove", "Print"], "E_EXPORT_SETTING");
    e.ok(&["export-presets", "use", "oma"]);
    let v = e.ok(&["export-presets", "list"]);
    assert_eq!(v["current"], json!("Oma"));
    let app = v["settings"].clone();
    let v = e.ok(&["export", a, "--preset", "Oma", "--plan"]);
    assert_eq!(v["plan"]["settings"], app);
    let v = e.ok(&[
        "export",
        a,
        "--preset",
        "messages",
        "--quality",
        "60",
        "--plan",
    ]);
    let s = &v["plan"]["settings"];
    assert_eq!((&s["quality"], &s["dest"]), (&json!(60), &json!(d)));
    assert_eq!(s["resize"], json!({ "LongEdge": 2048 }));
    e.fails(
        &["export", a, "--preset", "nobody", "--plan"],
        "E_EXPORT_SETTING",
    );
}
