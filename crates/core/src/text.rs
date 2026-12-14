// SPDX-License-Identifier: GPL-3.0-or-later
//! The guidance text (S12 §3.1) read from the app's text file, so every front end shows the same words.
//!
//! Core embeds `app/src/text/en.json` instead of keeping a copy: that one file is what the Tauri app bundles and
//! what the Swift app gets through `rawflow serve`, so the words, the explain push values and their companions
//! cannot drift apart between the front ends. A file that does not parse yields `None`, never a panic.
use serde_json::{Map, Value};
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../../../app/src/text/en.json");

fn entries() -> Option<&'static Map<String, Value>> {
    static PARSED: OnceLock<Option<Value>> = OnceLock::new();
    PARSED
        .get_or_init(|| serde_json::from_str(EN_JSON).ok())
        .as_ref()?
        .get("text")?
        .as_object()
}

/// The text file's entry for `key` (a control id or a help key); None when there is none.
pub fn entry(key: &str) -> Option<&'static Map<String, Value>> {
    entries()?.get(key)?.as_object()
}

/// The plain `text` of a message entry such as `help.no_change`.
pub fn text(key: &str) -> Option<&'static str> {
    entry(key)?.get("text")?.as_str()
}

/// "{label}: {sentence} Example: {example}" (S12 §2.1 item 2); None unless all three are strings.
pub fn help_line(key: &str) -> Option<String> {
    let e = entry(key)?;
    let s = |k: &str| e.get(k)?.as_str();
    Some(format!(
        "{}: {} Example: {}",
        s("label")?,
        s("sentence")?,
        s("example")?
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn en_json_parses() {
        assert!(entries().is_some());
    }

    #[test]
    fn s12_help_line_format() {
        let line = help_line("basic.exposure_ev").unwrap();
        assert!(line.starts_with("Exposure: "));
        let e = entry("basic.exposure_ev").unwrap();
        let g = |k: &str| e[k].as_str().unwrap().to_string();
        assert_eq!(
            line,
            format!(
                "{}: {} Example: {}",
                g("label"),
                g("sentence"),
                g("example")
            )
        );
    }

    #[test]
    fn s12_help_texts() {
        assert_eq!(
            text("help.no_change"),
            Some("No visible change on this photo.")
        );
        assert_eq!(text("help.updating"), Some("Updating…"));
        assert_eq!(help_line("help.no_change"), None);
        assert_eq!(help_line("nope"), None);
        assert!(entry("nope").is_none());
    }
}
