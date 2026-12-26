// SPDX-License-Identifier: GPL-3.0-or-later
//! rawflow desktop app (S09): the Tauri 2 shell around `rawflow-core`. Command wrappers, event forwarding,
//! app state and window setup only; every rule lives in the core (ENGINEERING §2.2).
//!
//! The command layer is `rawflow-api` (S14 §2.1), re-exported here under its old paths:
//! - `commands`: the plain command functions and `AppState` (tested without a window)
//! - `card`: the v1 card commands (import, cull, back up, free the card), re-exported by `commands`
//! - `jobs`: `JobTable`, jobs, events; `error`: `IpcError` and the code registry
//! - `log`: the rotating log file
//!
//! This crate keeps every `tauri` item:
//! - `registry`: the Tauri wrappers and handler over the api's command table
//! - `bindings`: TypeScript generation into `app/src/bindings/`
//! - `menu`: the native menu from `keys.json`

pub mod bindings;
pub mod menu;
pub mod registry;

pub use api::{card, commands, jobs, log};

/// `api::error`, plus `blocking`, which needs Tauri's runtime and so stays in this crate.
pub mod error {
    pub use crate::registry::blocking;
    pub use api::error::*;
}
pub use api::{wind_down, QUIT_WAIT};

use commands::AppState;
use jobs::Emit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

/// The one quit path, for a closed window and for Cmd+Q or the Dock's Quit (`ExitRequested`): with jobs
/// running, true means "keep the app open"; a thread winds the jobs down, then exits. `done` is set
/// just before that exit, so the exit it triggers passes.
fn hold_quit(state: &Arc<AppState>, app: &tauri::AppHandle, done: &Arc<AtomicBool>) -> bool {
    if done.load(Ordering::SeqCst) || state.jobs.running() == 0 {
        return false;
    }
    if state.jobs.start_quit() {
        let (state, app, done) = (state.clone(), app.clone(), done.clone());
        std::thread::spawn(move || {
            wind_down(&state.jobs, QUIT_WAIT);
            done.store(true, Ordering::SeqCst);
            app.exit(0);
        });
    }
    true
}

/// Starts the app. A library that cannot open does not stop it: every library command answers the
/// open error and the UI shows its start screen (S09 §2 item 8).
// ponytail: identifier `org.rawflow.app` in tauri.conf.json is a placeholder (JSON takes no comment); the owner picks the real one.
pub fn run() {
    crate::log::init(&rawflow_core::shoot::data_dir().join("logs"));
    let state = Arc::new(AppState::open_default());
    let (quit_state, exit_state) = (state.clone(), state.clone());
    let done = Arc::new(AtomicBool::new(false));
    let (close_done, exit_done) = (done.clone(), done);
    let built = registry::builder()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second launch focuses the running window (S09-A25).
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .on_menu_event(|app, event| {
            let events: Arc<dyn Emit> = Arc::new(registry::TauriEmit(app.clone()));
            menu::clicked(&events, event.id().as_ref());
        })
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Stop between items, then leave; the window closes within QUIT_WAIT.
                if hold_quit(&quit_state, window.app_handle(), &close_done) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            // The asset protocol serves only `<cache_dir>/thumbs/` (S09 §3.8). The cache dir can be moved with
            // RAWFLOW_CACHE_DIR, so the scope is set here rather than in tauri.conf.json.
            let thumbs = rawflow_core::shoot::cache_dir().join("thumbs");
            std::fs::create_dir_all(&thumbs)?;
            app.asset_protocol_scope().allow_directory(&thumbs, true)?;
            // `open_external` opens a credit link through the opener plugin (S09 §3.8).
            let handle = app.handle().clone();
            app.state::<Arc<AppState>>().set_url_opener(move |url| {
                handle
                    .opener()
                    .open_url(url, None::<&str>)
                    .map_err(|e| e.to_string())
            });
            // Today's copy of the library (S04 item 35), beside the start; a failure is a logged `job_failed`.
            let events: Arc<dyn Emit> = Arc::new(registry::TauriEmit(app.handle().clone()));
            let _ = commands::library_copy_daily(&app.state::<Arc<AppState>>(), &events, ());
            match menu::build(app.handle()) {
                Ok(m) => {
                    app.set_menu(m)?;
                }
                Err(e) => {
                    crate::log::bug("E_INTERNAL", &format!("the menu could not be built: {e}"))
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            crate::log::bug("E_INTERNAL", &format!("the window could not start: {e}"));
            eprintln!("rawflow: the window could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(move |app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            if hold_quit(&exit_state, app, &exit_done) {
                api.prevent_exit();
            }
        }
    });
}
