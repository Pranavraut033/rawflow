// SPDX-License-Identifier: GPL-3.0-or-later
//! rawflow desktop app (S09): the Tauri 2 shell around `rawflow-core`. Command wrappers, event forwarding,
//! app state and window setup only; every rule lives in the core (ENGINEERING §2.2).
//!
//! - `commands`: the plain command functions and `AppState` (tested without a window)
//! - `registry`: the one command table (Tauri wrappers, handler, generator input)
//! - `jobs`: `JobTable`, jobs, events; `error`: `IpcError` and the code registry
//! - `bindings`: TypeScript generation into `app/src/bindings/`

pub mod bindings;
pub mod commands;
pub mod error;
pub mod jobs;
pub mod registry;

use commands::AppState;
use std::sync::Arc;
use tauri::Manager;

/// Starts the app. Exits with status 1 when the library cannot be opened.
// ponytail: no start screen yet (S09 §2 item 8, S10); a library that cannot open prints its error and exits.
pub fn run() {
    let state = match AppState::open_default() {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("rawflow: {}: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    };
    // ponytail: no v1 migration in Phase 1 (S09 §2 item 8 step 2; Phase 2).
    // ponytail: no settings tables or `settings_*`/`local_*` commands in Phase 1 (S09 §3.7).
    // ponytail: no single-instance plugin in Phase 1 (S09 §2 item 10); a second launch opens a second window.
    // ponytail: no log file in Phase 1 (S09 §2 item 12); errors go to stderr.
    // ponytail: no quit-time cancel of `export_run` in Phase 1 (S09 §2 item 11); a killed export leaves a
    // `.rawflow-tmp` that the core's `repair` clears on the next run.
    // ponytail: identifier `org.rawflow.app` in tauri.conf.json is a placeholder (JSON takes no comment); the owner picks the real one.
    let built = registry::builder()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            // The asset protocol serves only `<cache_dir>/thumbs/` (S09 §3.8). The cache dir can be moved with
            // RAWFLOW_CACHE_DIR, so the scope is set here rather than in tauri.conf.json.
            let thumbs = rawflow_core::shoot::cache_dir().join("thumbs");
            std::fs::create_dir_all(&thumbs)?;
            app.asset_protocol_scope().allow_directory(&thumbs, true)?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = built {
        eprintln!("rawflow: the window could not start: {e}");
        std::process::exit(1);
    }
}
