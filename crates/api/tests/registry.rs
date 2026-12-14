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
