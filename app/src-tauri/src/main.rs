// SPDX-License-Identifier: GPL-3.0-or-later
// Prevents an extra console window on Windows in release; harmless elsewhere.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rawflow_app::run();
}
