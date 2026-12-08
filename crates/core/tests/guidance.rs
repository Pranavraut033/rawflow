// SPDX-License-Identifier: GPL-3.0-or-later
//! S12 §2.2 explained auto: `auto::reason_parts` and `auto::FRAGMENTS`.

use rawflow_core::auto::{decide, reason_parts, Facts, Rules, FRAGMENTS};
use std::collections::BTreeMap;

fn parts(reason: &str) -> Vec<(String, Vec<String>)> {
    reason_parts(reason)
}

fn p(key: &str, values: &[&str]) -> (String, Vec<String>) {
    (
        key.to_string(),
        values.iter().map(|v| v.to_string()).collect(),
    )
}

#[test]
fn s12_a18_parts_of_a_golden_hour_reason() {
    assert_eq!(
        parts("Golden Hour Boost 80% — sunset (80%), warm light kept · 35 mm, ISO 100"),
        vec![
            p("auto.preset", &["Golden Hour Boost", "80"]),
            p("auto.scene", &["sunset", "80"]),
            p("auto.warm_light_kept", &[]),
            p("auto.focal", &["35"]),
            p("auto.iso", &["100"]),
        ]
    );
}

fn test_rules() -> Rules {
    serde_json::from_str(
        r#"{"schema":1,"scene_min_p":0.4,"scene_min_margin":0.1,
        "rules":[
          {"if":{"scene":["sunset"]},"preset":"golden-hour-boost","strength":0.8,"why":"{scene}, warm light kept"},
          {"if":{"scene":["none"],"shutter_min_s":0.066,"iso_min":1600},"preset":"night-city","why":"long exposure at high ISO (likely night)"},
          {"preset":"true-natural","why":"{scene}"}],
        "modifiers":[{"if":{"flash":true},"auto_wb":"off","why":"flash, white balance as shot"}]}"#,
    )
    .unwrap()
}

fn scores(v: &[(&str, f32)]) -> BTreeMap<String, f32> {
    v.iter().map(|(k, p)| (k.to_string(), *p)).collect()
}

#[test]
fn s12_a19_reasons_built_by_decide_map_to_keys() {
    let r = test_rules();
    let names = BTreeMap::new();
    let facts = Facts::default();
    // No confident scene.
    let d = decide(
        &r,
        &facts,
        Some(&scores(&[("snow", 0.3), ("sky", 0.28)])),
        &names,
    );
    assert!(
        parts(&d.reason).contains(&p("auto.no_scene", &[])),
        "{}",
        d.reason
    );
    // No scores at all: rules only.
    let d = decide(&r, &facts, None, &names);
    assert!(
        parts(&d.reason).contains(&p("auto.rules_only", &[])),
        "{}",
        d.reason
    );
    // `flash, white balance as shot` stays one part.
    let flash = Facts {
        flash: true,
        ..Default::default()
    };
    let d = decide(&r, &flash, Some(&scores(&[("sunset", 0.9)])), &names);
    let got = parts(&d.reason);
    assert_eq!(
        got.iter().filter(|(k, _)| k == "auto.flash").count(),
        1,
        "{got:?}"
    );
    assert!(got.iter().all(|(k, _)| !k.is_empty()), "{got:?}");
    // A fixed fragment followed by ` ({p}%)` keeps the percent as a value.
    let night = Facts {
        iso: Some(6400),
        shutter_s: Some(0.1),
        ..Default::default()
    };
    let d = decide(&r, &night, Some(&scores(&[("sky", 0.2)])), &names);
    assert!(parts(&d.reason)
        .iter()
        .any(|(k, _)| k == "auto.long_exposure"));
    assert_eq!(
        parts("True Natural 100% — long exposure at high ISO (likely night) (62%)")
            .last()
            .unwrap(),
        &p("auto.long_exposure", &["62"])
    );
    // An unknown fragment is key "" and shown as it is.
    assert_eq!(
        parts("True Natural 100% — foo").last().unwrap(),
        &p("", &["foo"])
    );
}

#[test]
fn s12_a19_every_rules_json_fragment_is_in_fragments() {
    let text =
        std::fs::read_to_string(rawflow_core::presets::presets_dir().join("rules.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let whys = ["rules", "modifiers"]
        .iter()
        .flat_map(|k| v[*k].as_array().unwrap().iter())
        .map(|r| r["why"].as_str().unwrap_or_default().to_string());
    let mut checked = 0;
    for why in whys {
        let frag = why.replace("{scene}", "");
        let frag = frag.trim_matches(|c| c == ',' || c == ' ');
        if frag.is_empty() {
            continue;
        }
        assert!(
            FRAGMENTS.iter().any(|(f, _)| *f == frag),
            "rules.json fragment {frag:?} is not in FRAGMENTS"
        );
        checked += 1;
    }
    assert!(checked >= 6);
    // Longest first, one key per fragment.
    assert!(FRAGMENTS.windows(2).all(|w| w[0].0.len() >= w[1].0.len()));
    let keys: std::collections::BTreeSet<_> = FRAGMENTS.iter().map(|(_, k)| *k).collect();
    assert_eq!(keys.len(), FRAGMENTS.len());
    assert!(FRAGMENTS.iter().all(|(_, k)| k.starts_with("auto.")));
}
