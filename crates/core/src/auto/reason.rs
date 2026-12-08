// SPDX-License-Identifier: GPL-3.0-or-later
//! Explained auto: split an auto-look reason into text-file keys (S12 §2.2, §3.1).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

/// Every reason fragment `decide` can write (its own and those of `presets/rules.json`), with its
/// S12 text key. Longest first, so `flash, white balance as shot` stays one part.
pub const FRAGMENTS: &[(&str, &str)] = &[
    (
        "long exposure at high ISO (likely night)",
        "auto.long_exposure",
    ),
    ("scene detection off (rules only)", "auto.rules_only"),
    ("brightened so snow stays white", "auto.snow_bright"),
    ("flash, white balance as shot", "auto.flash"),
    ("softer look at high ISO", "auto.high_iso_soft"),
    ("white balance checked", "auto.wb_checked"),
    ("warm light kept", "auto.warm_light_kept"),
    ("no clear scene", "auto.no_scene"),
];

type Part = (String, Vec<String>);

fn part(key: &str, values: &[&str]) -> Part {
    (
        key.to_string(),
        values.iter().map(|v| v.to_string()).collect(),
    )
}

/// `^(.*?) (\d+)% — `: the name, the percent and the rest.
fn split_preset(reason: &str) -> Option<(&str, &str, &str)> {
    const SEP: &str = "% — ";
    let mut from = 0;
    while let Some(rel) = reason.get(from..)?.find(SEP) {
        let at = from + rel;
        let head = reason.get(..at)?;
        let digits = head.bytes().rev().take_while(u8::is_ascii_digit).count();
        let cut = at - digits;
        if digits > 0 {
            if let Some(name) = head.get(..cut).and_then(|s| s.strip_suffix(' ')) {
                return Some((name, head.get(cut..)?, reason.get(at + SEP.len()..)?));
            }
        }
        from = at + 1;
    }
    None
}

/// `(p%)` at the end of `s`: the text before ` (` and `p`.
fn split_percent(s: &str) -> Option<(&str, &str)> {
    let body = s.strip_suffix("%)")?;
    let open = body.rfind(" (")?;
    let p = body.get(open + 2..)?;
    (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .then(|| body.get(..open).map(|name| (name, p)))
        .flatten()
}

/// The first part of `s`: its length in bytes, ending before `, ` or at the end; a fixed fragment
/// may hold `, ` itself.
fn next_part(s: &str) -> (Part, usize) {
    for (frag, key) in FRAGMENTS {
        let Some(rest) = s.strip_prefix(frag) else {
            continue;
        };
        if rest.is_empty() || rest.starts_with(", ") {
            return (part(key, &[]), frag.len());
        }
        // A fixed fragment followed by ` ({p}%)`.
        let end = rest.find(", ").unwrap_or(rest.len());
        if let Some(p) = rest
            .get(..end)
            .and_then(|r| r.strip_prefix(" ("))
            .and_then(|r| r.strip_suffix("%)"))
            .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            return (part(key, &[p]), frag.len() + end);
        }
    }
    let end = s.find(", ").unwrap_or(s.len());
    let text = s.get(..end).unwrap_or_default();
    match split_percent(text) {
        Some((scene, p)) => (part("auto.scene", &[scene, p]), end),
        None => (part("", &[text]), end),
    }
}

/// `reason` split into `(key, values)` parts, in order (S12 §2.2): the preset part, the whys left
/// to right, then the facts after ` · `. A part that matches nothing has key `""` and itself as
/// its one value. `apply`'s ", people in shadow lifted ~+N.N EV" fragment has no key (known gap),
/// so it is shown as written.
pub fn reason_parts(reason: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let rest = match split_preset(reason) {
        Some((name, pct, rest)) => {
            out.push(part("auto.preset", &[name, pct]));
            rest
        }
        None => reason,
    };
    let (whys, facts) = match rest.find(" · ") {
        Some(k) => (
            rest.get(..k).unwrap_or_default(),
            rest.get(k + " · ".len()..),
        ),
        None => (rest, None),
    };
    let mut s = whys;
    while !s.is_empty() {
        let (p, len) = next_part(s);
        out.push(p);
        s = s.get(len..).unwrap_or_default();
        s = s.strip_prefix(", ").unwrap_or(s);
    }
    for f in facts.into_iter().flat_map(|f| f.split(", ")) {
        if let Some(n) = f.strip_suffix(" mm").filter(|n| is_number(n)) {
            out.push(part("auto.focal", &[n]));
        } else if let Some(n) = f.strip_prefix("ISO ").filter(|n| is_number(n)) {
            out.push(part("auto.iso", &[n]));
        } else {
            out.push(part("", &[f]));
        }
    }
    out
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
