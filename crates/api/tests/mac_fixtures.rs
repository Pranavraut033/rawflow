// SPDX-License-Identifier: GPL-3.0-or-later
//! The JSON fixtures the Swift protocol types are tested on (S14-A16, Rust half): core and api
//! values, serialised as serve writes them, compared byte for byte with `mac/Tests/Fixtures/`.
//! The Swift half (`s14_a16_protocol_decodes_fixtures`) decodes each one with the generated types.
//! Re-bless after an intended type change with
//! `RAWFLOW_BLESS=1 cargo test -p rawflow-api --features serve --test mac_fixtures`.
//!
//! Values that vary from run to run (pids, temp paths, times) are fixed here, so the bytes are
//! stable; every value is still the core's own type, written by serde.
#![cfg(feature = "serve")]

use api::error::{ErrorCode, IpcError};
use api::jobs::{
    Event, JobDone, JobFailed, JobId, JobKind, JobProgress, JobResult, LibraryChanged, PhotoHashed,
    PreviewNotice, SettingsChanged,
};
use api::serve::protocol::{EventLine, FrameRef, ServeReady, PROTOCOL, SUPPORTED_PROTOCOLS};
use rawflow_core::edit::{EditDoc, Loaded};
use rawflow_core::library::{Flag, HistoryEntry, PhotoState, ScanReport, StateDoc};
use rawflow_core::migrate::{MigrationReport, RowNote};
use rawflow_core::presets::{PresetEntry, PresetState};
use rawflow_core::preview::{Backend, Histogram};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const HASH: &str = "5f1c0e3a8b9d2c4e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6";

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mac/Tests/Fixtures")
}

/// Pretty JSON with sorted keys and a final newline: the committed form.
fn text(value: &impl Serialize) -> String {
    format!("{:#}\n", serde_json::to_value(value).unwrap())
}

/// An event as serve writes it: `{"event": name, "payload": …}`.
fn event(name: &str, payload: impl Serialize) -> String {
    text(&EventLine {
        event: name.to_string(),
        payload: serde_json::to_value(payload).unwrap(),
    })
}

/// One `jobs::Event` through its own name and payload, as serve's emitter writes it.
fn job_event(e: Event) -> String {
    text(&EventLine {
        event: e.name().to_string(),
        payload: e.payload().unwrap(),
    })
}

fn doc(json: &str) -> EditDoc {
    match EditDoc::parse(json).unwrap() {
        Loaded::Current(d) => d,
        Loaded::Newer { .. } => panic!("{json} is not a current document"),
    }
}

fn job_done(kind: JobKind, job: u64, result: JobResult) -> String {
    job_event(Event::JobDone(JobDone {
        kind,
        job: JobId(job),
        result,
    }))
}

/// A document that sets every field the schema has: every panel control, the composites (curve,
/// HSL, split tone, crop, rotate, white-balance pick, retouch spots, masks) and `normalize`. The app keeps the document
/// it gets through the generated `EditDoc`, so a field that type dropped would be lost at the next
/// commit; the Swift half re-encodes this one strictly.
const FULL_DOC: &str = r#"{"v":3,"preset":"golden-hour@1.0.0","strength":0.8,
"normalize":{"auto_wb":"assist","exposure_target_ev":0.3,"subject_lift":0.2},
"ops":[
{"basic":{"exposure_ev":0.5,"contrast":10,"highlights":-20,"shadows":15,"whites":5,"blacks":-5,"skew":3,
"temp":12,"tint":-4,"vibrance":8,"saturation":-6,"wb_preset":"cloudy","wb_pick":[0.4,0.6],"monochrome":true,
"hsl":{"red":{"h":5,"s":-10,"l":2},"orange":{"h":-3,"s":4,"l":1},"yellow":{"h":1,"s":2,"l":3},
"green":{"h":-8,"s":-20,"l":0},"aqua":{"h":2,"s":0,"l":-4},"blue":{"h":-5,"s":12,"l":-6},
"purple":{"h":0,"s":3,"l":5},"magenta":{"h":4,"s":-2,"l":1}},
"split_tone":{"balance":10,"highlight_hue":40,"highlight_sat":20,"midtone_hue":120,"midtone_sat":10,"midtone_hue":120,"midtone_sat":5,"shadow_hue":220,"shadow_sat":15}}},
{"curve":{"luma":[[0,0],[0.5,0.55],[1,1]],"r":[[0,0],[1,0.95]],"g":[[0,0.02],[1,1]],"b":[[0,0],[1,1]]}},
{"detail":{"clarity":12,"nr":{"luma":20,"color":25},"sharpen":{"amount":40,"radius":1.2,"masking":30}}},
{"effects":{"fade":10,"vignette":-20,"grain":{"amount":15,"size":1.5}}},
{"optics":{"distortion":false,"distortion_amount":-12}},
{"geometry":{"crop":[0.1,0.1,0.8,0.8],"flip_h":true,"flip_v":false,"rotate":90,"straighten":2.5}},
{"retouch":{"spots":[{"kind":"heal","x":0.5,"y":0.4,"r":0.01,"feather":0.5,"sx":0.6,"sy":0.4},
{"kind":"clone","x":0.2,"y":0.3,"r":0.02,"feather":0.25,"sx":0.4,"sy":0.3}]}},
{"local":{"masks":[
{"parts":[{"shape":{"linear":{"x0":0,"y0":-0.5,"x1":1,"y1":1.5}}},
{"op":"subtract","invert":true,"shape":{"radial":{"x":0.5,"y":0.5,"rx":0.2,"ry":0.1,"angle":-30,"feather":0.5}}},
{"shape":{"brush":{"strokes":[{"r":0.02,"soft":0.5,"pts":[0,0,4095,4095]},{"r":0.01,"soft":0,"erase":true,"pts":[7,8]}]}}}],
"invert":true,"off":true,"amount":0.5,
"range":{"luma":[0,0.25,0.75,1],"colour":{"hue":210,"width":30,"soft":15}},
"adjust":{"exposure_ev":-1.5,"contrast":1,"highlights":2,"shadows":3,"whites":4,"blacks":5,"temp":6,"tint":7,"saturation":8}},
{"parts":[{"shape":{"subject":{"model":"u2net-human-seg"}}}]},
{"parts":[{"shape":{"sky":{"model":"sky"}}}]}]}}
]}"#;

/// Every fixture: file name and contents.
fn fixtures() -> Vec<(&'static str, String)> {
    let current = doc(
        r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5,"wb_preset":"daylight"}},{"effects":{"vignette":-20}}]}"#,
    );
    let state = PhotoState {
        hash: HASH.to_string(),
        document: StateDoc::Current(current.clone()),
        rating: 3,
        flag: Flag::Pick,
        look_source: "preset".to_string(),
        reason: Some("Daylight, outdoors".to_string()),
        rev_edit: 2,
        rev_rating: 1,
        rev_flag: 1,
        paths: vec![PathBuf::from("/photos/shoot/p0.jpg")],
        offline: false,
    };
    let entry = |seq, origin: &str, document, is_cursor| HistoryEntry {
        seq,
        origin: origin.to_string(),
        label: None,
        device: "Mac".to_string(),
        created_at: "2026-12-13T10:00:00Z".to_string(),
        rev: None,
        pinned: false,
        is_cursor,
        readable: true,
        document,
    };
    let history = vec![
        HistoryEntry {
            label: Some("Warmer".to_string()),
            rev: Some(4),
            pinned: true,
            ..entry(3, "edit", StateDoc::Current(current), true)
        },
        entry(
            2,
            "sync",
            StateDoc::Newer {
                v: 4,
                raw: r#"{"v":4}"#.to_string(),
            },
            false,
        ),
        HistoryEntry {
            readable: false,
            ..entry(
                1,
                "initial",
                StateDoc::Unreadable {
                    text: "{".to_string(),
                },
                false,
            )
        },
    ];
    let bins = |k: u32| (0..256).map(|i| (i * k) % 1000).collect::<Vec<u32>>();
    let histogram = Histogram {
        r: bins(3),
        g: bins(5),
        b: bins(7),
        luma: bins(11),
    };
    let preset = |id: &str, state| PresetEntry {
        id: id.to_string(),
        name: "Golden Hour".to_string(),
        version: "1.0.0".to_string(),
        category: "warm".to_string(),
        builtin: true,
        has_lut: false,
        state,
    };
    let presets = vec![
        preset("golden-hour@1.0.0", PresetState::Ok),
        preset("future@9.0.0", PresetState::NeedsNewer),
        preset("broken.json", PresetState::Problem("not JSON".to_string())),
    ];
    // A real core error with its named data, and the generic one without.
    let with_detail = match EditDoc::parse(r#"{"v":2,"ops":[{"basic":{"exposure_ev":99}}]}"#) {
        Err(e) => IpcError::from(e),
        Ok(_) => panic!("exposure 99 parsed"),
    };
    assert!(with_detail.detail.is_some());
    let without_detail = IpcError::internal();
    assert!(without_detail.detail.is_none());
    let frame = FrameRef {
        slot: 2,
        gen: 41,
        len: 6_144_032,
        count: 1,
        request_id: 17,
        session: 3,
        w: 1600,
        h: 960,
        kind: 0,
        backend: 1,
        embedded: false,
        ms: 12.5,
    };
    let ready = ServeReady {
        protocol: PROTOCOL,
        supported: SUPPORTED_PROTOCOLS.to_vec(),
        pid: 4242,
        ring: PathBuf::from("/cache/serve/4242-frames.bin"),
        slots: 4,
        slot_bytes: 26_230_784,
        backend: Backend::Cpu {
            reason: "RAWFLOW_NO_GPU is set".to_string(),
        },
    };
    let migration = MigrationReport {
        shoots: 2,
        photos: 40,
        skipped: vec![RowNote {
            source: "trip.db".to_string(),
            id: "7".to_string(),
            why: "no file".to_string(),
        }],
        unreadable: vec![],
    };
    let scan = ScanReport {
        listed: 3,
        new_pending: 3,
        known: 0,
        pending: 3,
        vanished: 0,
        unreadable: 0,
        cancelled: false,
    };

    vec![
        ("photo_state.json", text(&state)),
        ("edit_doc_full.json", text(&doc(FULL_DOC))),
        ("history.json", text(&history)),
        ("histogram.json", text(&histogram)),
        ("presets.json", text(&presets)),
        ("panel.json", text(&rawflow_core::edit::panel())),
        (
            "fine_tune.json",
            text(
                &rawflow_core::edit::fine_tune(&doc(
                    r#"{"v":2,"preset":"punchy@1.0.0","strength":0.7,"ops":[{"basic":{"contrast":5,"exposure_ev":0.3,"vibrance":-10}}]}"#,
                ))
                .unwrap(),
            ),
        ),
        ("ipc_error_detail.json", text(&with_detail)),
        ("ipc_error_plain.json", text(&without_detail)),
        ("frame_ref.json", text(&frame)),
        ("serve_ready.json", text(&ready)),
        (
            "backend_gpu.json",
            text(&Backend::Gpu {
                adapter: "Apple M1 Pro".to_string(),
            }),
        ),
        // One of each event, and a `job_done` of each `JobResult` the first slice and its tests
        // meet: `library_migrate_v1`, `library_scan`, `library_ensure_hashed`.
        ("event_serve_ready.json", event("serve_ready", &ready)),
        (
            "event_job_progress.json",
            job_event(Event::JobProgress(JobProgress {
                kind: JobKind::Migrate,
                job: JobId(1),
                done: 3,
                total: 40,
                current: Some(PathBuf::from("/photos/shoot/p2.jpg")),
            })),
        ),
        (
            "event_job_done_migrate.json",
            job_done(JobKind::Migrate, 1, JobResult::Migrate(migration)),
        ),
        (
            "event_job_done_scan.json",
            job_done(JobKind::Scan, 2, JobResult::Scan(scan)),
        ),
        (
            "event_job_done_ensure_hashed.json",
            job_done(
                JobKind::EnsureHashed,
                3,
                JobResult::EnsureHashed(HASH.to_string()),
            ),
        ),
        (
            "event_job_failed.json",
            job_event(Event::JobFailed(JobFailed {
                kind: JobKind::Scan,
                job: JobId(4),
                error: IpcError::job_busy(),
            })),
        ),
        (
            "event_library_changed.json",
            job_event(Event::LibraryChanged(LibraryChanged {
                hashes: vec![HASH.to_string()],
                folders: true,
            })),
        ),
        (
            "event_photo_hashed.json",
            job_event(Event::PhotoHashed(PhotoHashed {
                path: PathBuf::from("/photos/shoot/p0.jpg"),
                hash: HASH.to_string(),
            })),
        ),
        (
            "event_preview_notice.json",
            job_event(Event::PreviewNotice(PreviewNotice {
                code: ErrorCode::E_PREVIEW_GPU_LOST,
                text: "The graphics card was reset; previews use the CPU for now.".to_string(),
            })),
        ),
        (
            "event_settings_changed.json",
            job_event(Event::SettingsChanged(SettingsChanged {
                keys: vec!["theme".to_string()],
            })),
        ),
    ]
}

#[test]
fn s14_a16_fixtures_current() {
    let dir = dir();
    let fixtures = fixtures();
    if std::env::var_os("RAWFLOW_BLESS").is_some() {
        // A fixture dropped from the list is dropped from the folder too.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in &fixtures {
            std::fs::write(dir.join(name), text).unwrap();
        }
    }
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}; run with RAWFLOW_BLESS=1", dir.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut names: Vec<String> = fixtures.iter().map(|(n, _)| n.to_string()).collect();
    names.sort();
    assert_eq!(
        on_disk, names,
        "fixture files; re-bless with RAWFLOW_BLESS=1"
    );
    for (name, text) in &fixtures {
        let path = dir.join(name);
        let committed = std::fs::read_to_string(&path).unwrap();
        assert!(
            &committed == text,
            "{} is stale: run RAWFLOW_BLESS=1 cargo test -p rawflow-api --features serve --test mac_fixtures",
            path.display()
        );
        // Each one is valid JSON that serde reads back as it was written.
        let _: Value = serde_json::from_str(text).unwrap();
    }
}
