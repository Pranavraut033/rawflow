// SPDX-License-Identifier: GPL-3.0-or-later
//! The default CLI build carries neither type generator; the `schema` build carries schemars
//! only, and the Tauri app still has ts-rs (S14 §2.10 item 3). Case: S14-A13.

use std::process::Command;

/// The package names in `cargo tree -e normal` of `args`.
fn tree(args: &[&str]) -> Vec<String> {
    let out = Command::new(env!("CARGO"))
        .args([
            "tree", "-e", "normal", "--prefix", "none", "--format", "{p}",
        ])
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cargo tree {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect()
}

fn has(names: &[String], krate: &str) -> bool {
    names.iter().any(|n| n == krate)
}

#[test]
fn s14_a13_cli_tree_has_no_generators() {
    let cli = tree(&["-p", "rawflow-cli"]);
    assert!(!has(&cli, "ts-rs"), "default CLI build pulls ts-rs");
    assert!(!has(&cli, "schemars"), "default CLI build pulls schemars");

    let schema = tree(&["-p", "rawflow-cli", "--features", "schema"]);
    assert!(has(&schema, "schemars"), "schema build lacks schemars");
    assert!(!has(&schema, "ts-rs"), "schema build pulls ts-rs");

    assert!(
        has(&tree(&["-p", "rawflow-app"]), "ts-rs"),
        "the Tauri app lost ts-rs"
    );
}
