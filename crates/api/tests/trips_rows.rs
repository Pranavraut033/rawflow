// SPDX-License-Identifier: GPL-3.0-or-later
//! `card_trips_merge` and `card_trips_rows` on a fresh library: a merge past the last row changes nothing.

#[path = "../../core/tests/common/temp.rs"]
mod temp;

use api::card::{card_trips_merge, card_trips_rows, CardTripsMergeReq, CardTripsRowsReq};
use api::commands::AppState;
use api::jobs::{Emit, Event};
use rawflow_core::library::Library;
use rawflow_core::preview::Engine;
use rawflow_core::trips::{RowTag, TripRow};

struct NoEmit;
impl Emit for NoEmit {
    fn emit(&self, _: Event) {}
}

fn row(name: &str) -> TripRow {
    TripRow {
        name: name.into(),
        start: "2026-12-09".into(),
        end: "2026-12-09".into(),
        photos: 1,
        videos: 0,
        bytes: 1,
        already: 0,
        joins: None,
        include: true,
    }
}

#[test]
fn merge_out_of_range_is_a_no_op() {
    let root = std::env::temp_dir().join(format!("rawflow-trips-rows-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    temp::remove_at_end(&root);
    let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
    let state = AppState::new(lib, Engine::new(false));
    let rows = vec![row("A"), row("B")];

    let same = card_trips_merge(
        &state,
        &NoEmit,
        CardTripsMergeReq {
            rows: rows.clone(),
            index: 1,
        },
    )
    .unwrap();
    assert_eq!(same.rows, rows);
    assert_eq!(same.tags, vec![RowTag::NewTrip, RowTag::NewTrip]);
    assert_eq!(same.selected.len(), 2);

    let merged = card_trips_merge(&state, &NoEmit, CardTripsMergeReq { rows, index: 0 }).unwrap();
    assert_eq!(merged.rows.len(), 1);

    let none = card_trips_rows(&state, &NoEmit, CardTripsRowsReq { rows: vec![] }).unwrap();
    assert!(none.problem.is_some());
}
