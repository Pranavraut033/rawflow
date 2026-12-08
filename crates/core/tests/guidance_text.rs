// SPDX-License-Identifier: GPL-3.0-or-later
//! S12-A19, last clause: the text file's `auto.*` keys equal core's set. Fails until
//! `app/src/text/en.json` exists.

use rawflow_core::auto::FRAGMENTS;
use std::collections::BTreeSet;

#[test]
fn s12_a19_text_file_keys_equal_fragments() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/text/en.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let file: BTreeSet<String> = v["text"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| k.starts_with("auto."))
        .cloned()
        .collect();
    let mut core: BTreeSet<String> = FRAGMENTS.iter().map(|(_, k)| k.to_string()).collect();
    for k in [
        "auto.preset",
        "auto.scene",
        "auto.no_scene",
        "auto.rules_only",
        "auto.focal",
        "auto.iso",
    ] {
        core.insert(k.to_string());
    }
    assert_eq!(file, core);
}
