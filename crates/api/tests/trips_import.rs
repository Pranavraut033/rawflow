// SPDX-License-Identifier: GPL-3.0-or-later
//! `card_import_trips` with Auto on: a card with nothing for Auto to do is still a finished import.

#[path = "../../core/tests/common/temp.rs"]
mod temp;

use api::card::{card_import_trips, card_trips_plan, CardImportTripsReq, CardTripsPlanReq};
use api::commands::AppState;
use api::jobs::{Emit, Event, JobResult};
use rawflow_core::library::Library;
use rawflow_core::preview::Engine;
use rawflow_core::trips::TripSel;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct Ends(Mutex<mpsc::Sender<Event>>);
impl Emit for Ends {
    fn emit(&self, e: Event) {
        if matches!(e, Event::JobDone(_) | Event::JobFailed(_)) {
            let _ = self.0.lock().unwrap().send(e);
        }
    }
}

#[test]
fn an_import_with_nothing_for_auto_is_done_not_failed() {
    let root = std::env::temp_dir().join(format!("rawflow-trips-import-{}", std::process::id()));
    let card = root.join("card/DCIM/100");
    std::fs::create_dir_all(&card).unwrap();
    temp::remove_at_end(&root);
    std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
    std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
    // A video is copied, and is no photo Auto could edit.
    std::fs::write(card.join("C0001.MP4"), [7u8; 64]).unwrap();
    let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
    let state = Arc::new(AppState::new(lib, Engine::new(false)));
    let (tx, rx) = mpsc::channel();
    let events: Arc<dyn Emit> = Arc::new(Ends(Mutex::new(tx)));

    let src = root.join("card");
    let plan = card_trips_plan(&state, &*events, CardTripsPlanReq { src: src.clone() }).unwrap();
    let req = CardImportTripsReq {
        src,
        root: root.join("trips"),
        trips: vec![TripSel {
            name: "Lake".into(),
            start: plan.trips[0].start.clone(),
            end: plan.trips[0].end.clone(),
        }],
        auto: true,
    };
    card_import_trips(&state, &events, req).unwrap();
    match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
        Event::JobDone(d) => match d.result {
            JobResult::CardImportTrips(r) => {
                assert!(r.trips[0].folder.is_some());
                assert_eq!(r.auto, None);
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}
