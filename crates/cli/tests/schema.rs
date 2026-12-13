// SPDX-License-Identifier: GPL-3.0-or-later
//! The JSON Schema the Swift types come from (S14 §2.10 item 2), as `rawflow serve --schema`
//! writes it, matches the committed `mac/schema/rawflow.schema.json`, and its `commands` and
//! `events` maps match the command table and the event list. Case: S14-A11. Re-bless after an intended type change with
//! `RAWFLOW_BLESS=1` (then run `mac/tools/gen.sh`).
#![cfg(feature = "schema")]

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

fn committed() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mac/schema/rawflow.schema.json")
}

fn reference(v: &Value) -> &str {
    v["$ref"].as_str().unwrap_or("")
}

#[test]
fn s14_a11_schema_is_current() {
    // The export as `mac/tools/gen.sh` runs it, into a temp file.
    let tmp = std::env::temp_dir().join(format!("rawflow-schema-{}.json", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_rawflow"))
        .args(["serve", "--schema"])
        .arg(&tmp)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(0), "serve --schema failed");
    let text = std::fs::read_to_string(&tmp).unwrap();
    std::fs::remove_file(&tmp).unwrap();
    assert_eq!(text, api::serve::schema::text());
    let path = committed();
    if std::env::var_os("RAWFLOW_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run with RAWFLOW_BLESS=1", path.display()));
    assert!(
        on_disk == text,
        "{} is stale: run RAWFLOW_BLESS=1 cargo test -p rawflow-cli --features schema --test schema, then mac/tools/gen.sh",
        path.display()
    );

    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["$schema"], "http://json-schema.org/draft-07/schema#");
    let defs = &doc["definitions"];
    // `deny_unknown_fields` on the envelope: an unknown key in a request fails the schema too.
    assert_eq!(defs["Request"]["additionalProperties"], false);
    for wire in [
        "Request",
        "ReplyLine",
        "EventLine",
        "ServeReady",
        "FrameRef",
        "Panel",
        "IpcError",
    ] {
        assert!(defs.get(wire).is_some(), "{wire} missing from definitions");
    }

    // Every registered command but `share_qr_png`, with the table's kind.
    let commands = doc["commands"].as_object().unwrap();
    let want: BTreeSet<&str> = api::commands()
        .iter()
        .map(|c| c.name)
        .filter(|&n| n != "share_qr_png")
        .collect();
    let got: BTreeSet<&str> = commands.keys().map(String::as_str).collect();
    assert_eq!(got, want);
    for info in api::commands() {
        let Some(row) = commands.get(info.name) else {
            continue;
        };
        let kind = match info.kind {
            api::Kind::Quick => "quick",
            api::Kind::Job => "job",
            api::Kind::Raw => "raw",
        };
        assert_eq!(row["kind"], kind, "{}", info.name);
        match info.kind {
            api::Kind::Job => assert_eq!(
                reference(&row["res"]),
                "#/definitions/JobId",
                "{}",
                info.name
            ),
            api::Kind::Raw => assert_eq!(
                reference(&row["res"]),
                "#/definitions/FrameRef",
                "{}",
                info.name
            ),
            api::Kind::Quick => assert!(!row["res"].is_null(), "{}", info.name),
        }
        // Every `$ref` resolves.
        for key in ["req", "res"] {
            let r = reference(&row[key]);
            if let Some(name) = r.strip_prefix("#/definitions/") {
                assert!(
                    defs.get(name).is_some(),
                    "{}.{key}: {r} not defined",
                    info.name
                );
            }
        }
    }
    let state = &commands["library_state"];
    assert_eq!(reference(&state["req"]), "#/definitions/HashReq");
    assert_eq!(reference(&state["res"]), "#/definitions/PhotoState");
    assert_eq!(state["kind"], "quick");
    // A command without a request has `req: null`.
    assert_eq!(commands["preview_backend"]["req"], Value::Null);

    // Every S09 §3.5 event but `menu`, plus `serve_ready`, each pointing at its payload type.
    let events = doc["events"].as_object().unwrap();
    let mut want: BTreeSet<(&str, &str)> = api::jobs::EVENTS
        .iter()
        .copied()
        .filter(|&(name, _)| name != "menu")
        .collect();
    want.insert(("serve_ready", "ServeReady"));
    let got: BTreeSet<(&str, &str)> = events
        .iter()
        .map(|(name, v)| {
            (
                name.as_str(),
                reference(v).strip_prefix("#/definitions/").unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(got, want);
}
