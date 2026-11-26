// SPDX-License-Identifier: GPL-3.0-or-later
// ponytail: stub until P1 commands land; clap added with the first real command.
fn main() {
    eprintln!(
        "rawflow {}: no commands yet (P1 in progress)",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2);
}
