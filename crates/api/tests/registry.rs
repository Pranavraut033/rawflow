// SPDX-License-Identifier: GPL-3.0-or-later
//! S14-A15: the command table is unchanged by the move into `crates/api`. The fixture holds the
//! names and kinds recorded from `app/src-tauri/src/registry.rs` before the move (rebased onto
//! the trips work, so not the 68 rows of `8979c63`), plus `edit_panel` (S14 §2.11 item 4) and the native-parity commands (`edit_panel_*`, `library_grid_query`).

use api::{commands, Kind};

#[test]
fn s14_a15_registry_unchanged() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/registry.json")).expect("fixture parses");
    let want: Vec<(String, String)> = fixture
        .as_array()
        .expect("fixture is a list")
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap().to_owned(),
                row["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let got: Vec<(String, String)> = commands()
        .into_iter()
        .map(|c| {
            let kind = match c.kind {
                Kind::Quick => "quick",
                Kind::Job => "job",
                Kind::Raw => "raw",
            };
            (c.name.to_owned(), kind.to_owned())
        })
        .collect();
    assert_eq!(got, want);
}

#[test]
fn preview_focus_map_dispatches() {
    use api::commands::AppState;
    use api::jobs::{Emit, Event};
    use api::{dispatch, Reply};
    use rawflow_core::library::Library;
    use rawflow_core::preview::Engine;
    use rawflow_core::render::Linear;
    use serde_json::json;
    use std::sync::Arc;

    struct NoopEmit;
    impl Emit for NoopEmit {
        fn emit(&self, _e: Event) {}
    }

    let tmp = std::env::temp_dir().join(format!("rawflow-api-focus-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let lib = Library::open_in(&tmp.join("data"), &tmp.join("cache")).unwrap();
    let engine = Engine::new(false);
    let (w, h) = (320usize, 240usize);
    let px: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let v = if x < w / 2 && ((x / 8) + (y / 8)) % 2 == 0 {
                0.8
            } else {
                0.1
            };
            [v, v, v]
        })
        .collect();
    let session = engine
        .open_linear(Linear {
            px,
            w,
            h,
            orientation: 1,
            raw: false,
            knots: None,
            has_matrix: false,
        })
        .unwrap();
    let state = Arc::new(AppState::new(lib, engine));
    let emit: Arc<dyn Emit> = Arc::new(NoopEmit);
    let reply = dispatch(
        &state,
        &emit,
        "preview_focus_map",
        json!({ "session": session.0, "doc_json": "{\"v\":2}" }),
    );
    let _ = std::fs::remove_dir_all(&tmp);
    let Reply::Json(val) = reply else {
        panic!("expected Json reply, got {reply:?}");
    };
    // 320 × 240 in 2 px cells: edges are marked in the patterned left half, none in the flat right half.
    assert_eq!(val["cols"], 160);
    assert_eq!(val["rows"], 120);
    let scores = val["scores"].as_array().unwrap();
    assert_eq!(scores.len(), 160 * 120);
    let marked = |from: usize, to: usize| {
        scores
            .iter()
            .enumerate()
            .filter(|(i, s)| (from..to).contains(&(i % 160)) && s.as_f64().unwrap() >= 1.0)
            .count()
    };
    assert!(marked(0, 76) > 0);
    assert_eq!(marked(84, 160), 0);
}
