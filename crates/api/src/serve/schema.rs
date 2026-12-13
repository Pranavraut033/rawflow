// SPDX-License-Identifier: GPL-3.0-or-later
//! The one JSON Schema document the Swift types are generated from (S14 §2.10 item 2): draft-07,
//! schemars 0.8. `definitions` holds the wire types of §3.7, `Panel` and every request and response
//! type the `commands` map names; `commands` and `events` tie names to types, so no Swift code
//! has to guess. `rawflow serve --schema <path>` writes [`text`]; the committed copy is
//! `mac/schema/rawflow.schema.json`, checked by `s14_a11_schema_is_current`.

use schemars::gen::{SchemaGenerator, SchemaSettings};
use serde_json::{json, Map, Value};

use super::protocol::{EventLine, FrameRef, ReplyLine, Request, ServeReady};
use crate::jobs::{
    JobDone, JobFailed, JobProgress, LibraryChanged, PhotoHashed, PreviewNotice, SettingsChanged,
};
use crate::registry::{schema_table, Kind};
use rawflow_core::edit::Panel;
use rawflow_core::library::Setting;

/// The Raw row that answers a PNG, not frames: left out until the Presets slice decides its serve
/// form (§2.4).
const NOT_IN_SERVE: &[&str] = &["share_qr_png"];

/// The schema document as JSON.
pub fn document() -> Value {
    let mut g: SchemaGenerator = SchemaSettings::draft07().into_generator();

    let mut commands = Map::new();
    for row in schema_table(&mut g) {
        if NOT_IN_SERVE.contains(&row.name) {
            continue;
        }
        // A Raw row's bytes go to the frame ring; its reply is a `FrameRef` (§2.5 item 8).
        let res = row.res.unwrap_or_else(|| g.subschema_for::<FrameRef>());
        let kind = match row.kind {
            Kind::Quick => "quick",
            Kind::Job => "job",
            Kind::Raw => "raw",
        };
        commands.insert(
            row.name.to_string(),
            json!({ "req": row.req, "res": res, "kind": kind }),
        );
    }

    // S09 §3.5 without `menu` (serve has no menu bar), plus serve's own `serve_ready`; the
    // schema test holds this list to `jobs::EVENTS`.
    let events = json!({
        "job_progress": g.subschema_for::<JobProgress>(),
        "job_done": g.subschema_for::<JobDone>(),
        "job_failed": g.subschema_for::<JobFailed>(),
        "library_changed": g.subschema_for::<LibraryChanged>(),
        "photo_hashed": g.subschema_for::<PhotoHashed>(),
        "preview_notice": g.subschema_for::<PreviewNotice>(),
        "settings_changed": g.subschema_for::<SettingsChanged>(),
        "serve_ready": g.subschema_for::<ServeReady>(),
    });

    // The envelope types (§3.7), the panel (§3.4) and `Setting` (§2.10 item 5: `settings_get`
    // answers plain JSON, which the app reads through it), whether or not a command names them.
    g.subschema_for::<Request>();
    g.subschema_for::<ReplyLine>();
    g.subschema_for::<EventLine>();
    g.subschema_for::<Panel>();
    g.subschema_for::<Setting>();

    json!({
        "$schema": g.settings().meta_schema,
        "title": "rawflow serve protocol",
        "definitions": g.take_definitions(),
        "commands": commands,
        "events": events,
    })
}

/// The exact bytes of the schema file: [`document`] pretty-printed, with a final newline. The
/// export and the drift test both use this, so they agree byte for byte.
pub fn text() -> String {
    format!("{:#}\n", document())
}
