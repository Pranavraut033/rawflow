// SPDX-License-Identifier: GPL-3.0-or-later
//! S11 §2.1: every acceptance case has a home. `cases` returns the ids that have none (and the
//! documentation gaps: an id cited with no row, an id missing from S11 §3.3).
//! Run `cargo test -p rawflow-core --test cases -- --ignored --nocapture` for the Phase 2 list.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Id = (u32, u32);

fn fmt(id: Id) -> String {
    format!("S{:02}-A{}", id.0, id.1)
}

/// Every `Snn-An` in `text` with the end of a range (`Snn-An–Am`, en dash) when there is one.
fn scan_ids(text: &str) -> Vec<(Id, Option<u32>, bool)> {
    let c: Vec<char> = text.chars().collect();
    let num = |from: usize| -> (u32, usize) {
        let mut j = from;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
        (
            c[from..j].iter().collect::<String>().parse().unwrap_or(0),
            j,
        )
    };
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let id_here = c[i] == 'S'
            && (i == 0 || !c[i - 1].is_alphanumeric())
            && digit(i + 1)
            && digit(i + 2)
            && c.get(i + 3) == Some(&'-')
            && c.get(i + 4) == Some(&'A')
            && digit(i + 5);
        if !id_here {
            i += 1;
            continue;
        }
        let sheet: u32 = c[i + 1..i + 3]
            .iter()
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        let (n, mut j) = num(i + 5);
        let mut end = None;
        if c.get(j) == Some(&'–') && c.get(j + 1) == Some(&'A') && digit(j + 2) {
            let (m, k) = num(j + 2);
            end = Some(m);
            j = k;
        }
        let bold =
            i >= 2 && c[i - 2] == '*' && c[i - 1] == '*' && c[j..].starts_with(&[':', '*', '*']);
        out.push(((sheet, n), end, bold));
        i = j;
    }
    out
}

fn walk(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !matches!(e.file_name().to_str(), Some("target" | "node_modules")) {
                walk(&p, keep, out);
            }
        } else if keep(&p) {
            out.push(p);
        }
    }
}

/// Ids of the test functions named `sNN_aN_…` in `text` that `counts` accepts. `kw` is the
/// function keyword with its space; `is_attr` tells an attribute line; `counts` gets the
/// attributes (the text before the keyword on its line, then the lines above). With `strict`
/// (Swift), comment lines above are skipped but never counted, and the walk up stops at a line
/// holding another function, so a doc comment or a one-line test above a helper never homes it.
fn named_tests(
    text: &str,
    kw: &str,
    is_attr: fn(&str) -> bool,
    counts: fn(&str) -> bool,
    strict: bool,
) -> Vec<Id> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (ln, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let Some(at) = line.find(&format!("{kw}s")) else {
            continue;
        };
        let b = line.as_bytes();
        if at > 0
            && !(b[at - 1] == b' ' || b[at - 1] == b'\t')
            && !line[..at].ends_with("pub(crate) ")
        {
            continue;
        }
        let name: String = line[at + kw.len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let nb = name.as_bytes();
        let ok = nb.len() > 5
            && nb[0] == b's'
            && nb[1].is_ascii_digit()
            && nb[2].is_ascii_digit()
            && nb[3..5] == *b"_a";
        if !ok {
            continue;
        }
        let digits = name[5..].chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || name.as_bytes().get(5 + digits) != Some(&b'_') {
            continue;
        }
        // Attributes: the text before the keyword, then the lines above while they are
        // attributes, comments or blank.
        let mut attrs = line[..at].to_string();
        for prev in lines[..ln].iter().rev() {
            let t = prev.trim();
            if strict && (t.starts_with("//") || t.is_empty()) {
                continue;
            }
            if strict && t.contains(kw) {
                break;
            }
            if is_attr(t) || t.starts_with("//") || t.is_empty() {
                attrs.push_str(t);
            } else {
                break;
            }
        }
        if counts(&attrs) {
            let sheet = name[1..3].parse().unwrap_or(0);
            out.push((sheet, name[5..5 + digits].parse().unwrap_or(0)));
            // Chained ids of the same sheet: `s08_a47_a48_a49_…` homes A47, A48 and A49.
            let mut rest = &name[5 + digits..];
            while let Some(r) = rest.strip_prefix("_a") {
                let n = r.chars().take_while(char::is_ascii_digit).count();
                if n == 0 || r.as_bytes().get(n) != Some(&b'_') {
                    break;
                }
                out.push((sheet, r[..n].parse().unwrap_or(0)));
                rest = &r[n..];
            }
        }
    }
    out
}

/// Ids of the non-`#[ignore]` Rust tests named `sNN_aN_…` in `text`.
fn rust_tests(text: &str) -> Vec<Id> {
    named_tests(
        text,
        "fn ",
        |t| t.starts_with("#["),
        |a| a.contains("test]") && !a.contains("#[ignore"),
        false,
    )
}

/// S14 §2.16 item 4: ids of the Swift Testing functions named `s14_aN_…` (or the fixture prefix
/// `s99_`) in `text` whose `@Test` attribute has no `.disabled`.
fn swift_tests(text: &str) -> Vec<Id> {
    named_tests(
        text,
        "func ",
        |t| t.starts_with('@'),
        |a| {
            let code = strip_strings(a);
            code.contains("@Test") && !code.contains(".disabled")
        },
        true,
    )
    .into_iter()
    .filter(|id| matches!(id.0, 14 | 99))
    .collect()
}

/// `text` with the contents of its `"…"` literals removed, so a test title that mentions
/// `.disabled` is not read as the trait.
fn strip_strings(text: &str) -> String {
    let mut out = String::new();
    let (mut inside, mut escaped) = (false, false);
    for c in text.chars() {
        if inside {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                inside = false;
                out.push(c);
            }
        } else {
            if c == '"' {
                inside = true;
            }
            out.push(c);
        }
    }
    out
}

/// Ids whose app test title starts with `SNN-AN` (a quote, the id, then not a digit).
fn app_titles(text: &str) -> Vec<Id> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for i in 1..c.len() {
        if matches!(c[i - 1], '"' | '\'' | '`') && c[i] == 'S' {
            let rest: String = c[i..].iter().take(12).collect();
            if let Some(&(id, _, _)) = scan_ids(&rest).first() {
                if fmt(id).len() <= rest.len() && rest.starts_with(&fmt(id)) {
                    out.push(id);
                }
            }
        }
    }
    out
}

/// S11 §2.1. Returns the ids that need attention for phases up to `exited_phase` (or
/// `phase_override`): unhomed ids as `Snn-An`, the documentation gaps as `Snn-An: reason`.
/// Phases are decimals (S14 §7 Q7): Phase N1 is written `5.5`.
pub fn cases(
    spec_dir: &Path,
    test_dirs: &[PathBuf],
    app_test_dir: &Path,
    swift_test_dir: &Path,
    state_file: &Path,
    phase_override: Option<f64>,
) -> Vec<String> {
    let limit = phase_override.unwrap_or_else(|| {
        std::fs::read_to_string(state_file)
            .unwrap_or_else(|e| panic!("{}: {e}", state_file.display()))
            .lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix("exited_phase:")?
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|p| p.is_finite())
            })
            .unwrap_or_else(|| panic!("no `exited_phase: N` line in {}", state_file.display()))
    });

    let (mut rows, mut cited, mut manual) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut phase: BTreeMap<Id, f64> = BTreeMap::new();
    let mut sheets = Vec::new();
    walk(
        spec_dir,
        &|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('S') && n.ends_with(".md"))
        },
        &mut sheets,
    );
    for sheet in sheets {
        let is_s11 = sheet
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("S11"));
        let text = std::fs::read_to_string(&sheet).unwrap_or_default();
        // 0 normal, 1 the §3.3 table, 2 the §5a table (S11 only).
        let mut mode = 0;
        for line in text.lines() {
            if is_s11 && line.starts_with('#') {
                mode = if line.starts_with("### 3.3") {
                    1
                } else if line.starts_with("### 5a") {
                    2
                } else {
                    0
                };
                continue;
            }
            let cells: Vec<&str> = line.split('|').collect();
            let first = if line.starts_with("| S") {
                cells.get(1).copied()
            } else {
                None
            };
            match mode {
                1 => {
                    let p = cells
                        .get(3)
                        .and_then(|c| c.trim().parse::<f64>().ok())
                        .filter(|p| p.is_finite());
                    if let (Some(first), Some(p)) = (first, p) {
                        for ((sh, a), end, _) in scan_ids(first) {
                            for n in a..=end.unwrap_or(a) {
                                let e = phase.entry((sh, n)).or_insert(p);
                                *e = e.min(p);
                            }
                        }
                    }
                }
                2 => {
                    for (id, _, _) in first.map(scan_ids).unwrap_or_default() {
                        manual.insert(id);
                    }
                }
                _ => {
                    // S99 is the check's own fixture prefix; S11 mentions it in prose.
                    let keep = |id: Id| !(is_s11 && id.0 == 99);
                    for (id, _, _) in first.map(scan_ids).unwrap_or_default() {
                        if keep(id) {
                            rows.insert(id);
                        }
                    }
                    for (id, _, bold) in scan_ids(line) {
                        if keep(id) {
                            cited.insert(id);
                            if bold {
                                rows.insert(id);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut built: BTreeSet<Id> = BTreeSet::new();
    let mut rs = Vec::new();
    for d in test_dirs {
        walk(d, &|p| p.extension().is_some_and(|e| e == "rs"), &mut rs);
    }
    for f in rs {
        built.extend(rust_tests(&std::fs::read_to_string(f).unwrap_or_default()));
    }
    let mut ts = Vec::new();
    walk(
        app_test_dir,
        &|p| {
            let n = p.to_string_lossy();
            n.ends_with(".test.ts") || n.ends_with(".test.tsx")
        },
        &mut ts,
    );
    for f in ts {
        built.extend(app_titles(&std::fs::read_to_string(f).unwrap_or_default()));
    }

    let mut swift = Vec::new();
    walk(
        swift_test_dir,
        &|p| p.extension().is_some_and(|e| e == "swift"),
        &mut swift,
    );
    for f in swift {
        built.extend(swift_tests(&std::fs::read_to_string(f).unwrap_or_default()));
    }

    let mut out = Vec::new();
    for &id in &rows {
        match phase.get(&id) {
            None => out.push(format!("{}: missing from S11 §3.3", fmt(id))),
            Some(&p) if p <= limit && !built.contains(&id) && !manual.contains(&id) => {
                out.push(fmt(id));
            }
            _ => {}
        }
    }
    for &id in cited.difference(&rows) {
        out.push(format!("{}: cited but has no row", fmt(id)));
    }
    out
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn real(phase: Option<f64>) -> Vec<String> {
    let r = root();
    cases(
        &r.join("docs/v2/specs"),
        &[r.join("crates"), r.join("app/src-tauri")],
        &r.join("app"),
        &r.join("mac/Tests"),
        &r.join("docs/v2/STATE.md"),
        phase,
    )
}

#[test]
fn cases_all_homed() {
    let missing = real(None);
    assert!(missing.is_empty(), "cases without a home: {missing:#?}");
}

/// Phase progress: prints what is still unhomed for the phase being built (not a gate).
#[test]
#[ignore]
fn cases_dry_run_phase5() {
    let v = real(Some(5.0));
    println!("{} unhomed for phase 5:", v.len());
    for id in &v {
        println!("{id}");
    }
}

// --- S11-A14, A15: the check on temp sheets with the reserved S99 prefix ---

struct Fixture {
    map: &'static str,
    manual: &'static str,
    sheet: &'static str,
    rust: &'static str,
    app: &'static str,
    swift: &'static str,
    exited: &'static str,
}

impl Fixture {
    fn run(&self, phase_override: Option<f64>) -> Vec<String> {
        let d = common::tmp_dir("cases");
        let (spec, tests, app) = (d.join("specs"), d.join("tests"), d.join("app"));
        // Nested, as `mac/Tests/RawflowKitTests/` is.
        let (mac, swift_dir) = (d.join("mac"), d.join("mac/Kit"));
        for p in [&spec, &tests, &app, &swift_dir] {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(
            spec.join("S11-tests.md"),
            format!(
                "### 3.3 Cases\n| Ids | Suite | Phase | Note |\n|---|---|---|---|\n{}\n### 5a. Manual\n| Case | Phase |\n{}\n",
                self.map, self.manual
            ),
        )
        .unwrap();
        std::fs::write(spec.join("S99-temp.md"), self.sheet).unwrap();
        std::fs::write(tests.join("t.rs"), self.rust).unwrap();
        std::fs::write(app.join("a.test.tsx"), self.app).unwrap();
        std::fs::write(swift_dir.join("T.swift"), self.swift).unwrap();
        std::fs::write(
            d.join("STATE.md"),
            format!("exited_phase: {}\n", self.exited),
        )
        .unwrap();
        let v = cases(
            &spec,
            &[tests],
            &app,
            &mac,
            &d.join("STATE.md"),
            phase_override,
        );
        let _ = std::fs::remove_dir_all(d);
        v
    }
}

const ROW: &str = "| S99-A1 | a case |\n";
const MAP: &str = "| S99-A1 | t.rs | 1 | |\n";
const BASE: Fixture = Fixture {
    map: MAP,
    manual: "",
    sheet: ROW,
    rust: "",
    app: "",
    swift: "",
    exited: "1",
};

#[test]
fn s11_a14_unhomed_row_is_returned() {
    assert_eq!(BASE.run(None), ["S99-A1"]);
    let with = |rust| Fixture { rust, ..BASE };
    assert!(with("#[test]\nfn s99_a1_x() {}\n").run(None).is_empty());
    assert_eq!(
        with("#[test]\n#[ignore]\nfn s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
    // Attributes in any order, and on the same line.
    assert!(with("#[test] fn s99_a1_x() {}\n").run(None).is_empty());
    assert_eq!(
        with("#[ignore] #[test] fn s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
}

#[test]
fn s11_a14_trailing_underscore_matters() {
    let f = Fixture {
        map: "| S99-A10 | t.rs | 1 | |\n",
        sheet: "| S99-A10 | ten |\n",
        rust: "#[test]\nfn s99_a1_x() {}\n",
        ..BASE
    };
    assert_eq!(f.run(None), ["S99-A10"]);
    let f = Fixture {
        rust: "#[test]\nfn s99_a10_x() {}\n",
        ..f
    };
    assert!(f.run(None).is_empty());
}

#[test]
fn s11_a14_chained_ids_each_count() {
    let f = Fixture {
        map: "| S99-A1 | t.rs | 1 | |\n| S99-A10 | t.rs | 1 | |\n",
        sheet: "| S99-A1 | one |\n| S99-A10 | ten |\n",
        rust: "#[test]\nfn s99_a10_a1_x() {}\n",
        ..BASE
    };
    assert!(f.run(None).is_empty());
    // `a10x` is a word, not an id: A10 stays unhomed.
    let f = Fixture {
        rust: "#[test]\nfn s99_a1_a10x() {}\n",
        ..f
    };
    assert_eq!(f.run(None), ["S99-A10"]);
}

#[test]
fn s11_a14_app_title_and_manual_row_count() {
    let f = Fixture {
        app: "it('S99-A1 shows the thing', () => {});\n",
        ..BASE
    };
    assert!(f.run(None).is_empty());
    // A title that only starts like the id does not.
    let f = Fixture {
        app: "it(\"S99-A12 other\", () => {});\n",
        ..BASE
    };
    assert_eq!(f.run(None), ["S99-A1"]);
    let f = Fixture {
        manual: "| S99-A1 | 1 | does | sees |\n",
        ..BASE
    };
    assert!(f.run(None).is_empty());
}

#[test]
fn s11_a15_gaps_and_phase_gate() {
    // Cited in text with no row.
    let f = Fixture {
        sheet: "| S99-A1 | a case, see S99-A7 |\n",
        rust: "#[test]\nfn s99_a1_x() {}\n",
        ..BASE
    };
    assert_eq!(f.run(None), ["S99-A7: cited but has no row"]);
    // A row missing from §3.3.
    let f = Fixture {
        sheet: "| S99-A1 | a |\n| S99-A8 | b |\n",
        rust: "#[test]\nfn s99_a1_x() {}\n",
        ..BASE
    };
    assert_eq!(f.run(None), ["S99-A8: missing from S11 §3.3"]);
    // Bold ids are rows too.
    let f = Fixture {
        sheet: "**S99-A1:** a case\n",
        ..BASE
    };
    assert_eq!(f.run(None), ["S99-A1"]);
    // Above `exited_phase` is ignored; an override brings it back.
    let f = Fixture {
        map: "| S99-A1 | t.rs | 3 | |\n",
        ..BASE
    };
    assert!(f.run(None).is_empty());
    assert_eq!(f.run(Some(3.0)), ["S99-A1"]);
}

#[test]
fn s14_a40_cases_reads_swift_and_n1() {
    let with = |swift| Fixture { swift, ..BASE };
    // A Swift Testing function homes the case, with `@Test` on its line or above.
    assert!(with("@Test func s99_a1_x() {}\n").run(None).is_empty());
    assert!(
        with("@Test(\"named\")\n@MainActor\nfunc s99_a1_x() async throws {}\n")
            .run(None)
            .is_empty()
    );
    // A disabled test does not; nor does a plain function or one in a comment.
    assert_eq!(
        with("@Test(.disabled(\"later\")) func s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
    assert_eq!(
        with("@Test(.disabled(\"later\"))\nfunc s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
    assert_eq!(with("func s99_a1_x() {}\n").run(None), ["S99-A1"]);
    // A doc comment that mentions `@Test`, or a one-line test on the line above, does not home a
    // plain helper; a title that mentions `.disabled` is still an enabled test.
    assert_eq!(
        with("/// Like `@Test`, but a helper.\nfunc s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
    assert_eq!(
        with("@Test func other() {}\nfunc s99_a1_x() {}\n").run(None),
        ["S99-A1"]
    );
    assert!(
        with("@Test(\"handles .disabled state\")\nfunc s99_a1_x() {}\n")
            .run(None)
            .is_empty()
    );
    assert!(with("@Test\n/// The case.\nfunc s99_a1_x() {}\n")
        .run(None)
        .is_empty());
    assert_eq!(with("// @Test func s99_a1_x() {}\n").run(None), ["S99-A1"]);
    // Phase N1 is 5.5: ignored at 5, checked at 5.5 and later.
    let n1 = |exited| Fixture {
        map: "| S99-A1 | t.rs | 5.5 | |\n",
        exited,
        ..BASE
    };
    assert!(n1("5").run(None).is_empty());
    assert_eq!(n1("5.5").run(None), ["S99-A1"]);
    assert_eq!(n1("6").run(None), ["S99-A1"]);
    assert_eq!(n1("5").run(Some(5.5)), ["S99-A1"]);
    // Built in Swift, an N1 row passes once N1 has exited.
    let f = Fixture {
        swift: "@Test func s99_a1_x() {}\n",
        ..n1("5.5")
    };
    assert!(f.run(None).is_empty());
}
