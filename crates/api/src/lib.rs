// SPDX-License-Identifier: GPL-3.0-or-later
//! The front doors' shared command layer (S14 §2.1): the one command table, `AppState`, jobs and
//! events, `IpcError` and the log. The Tauri app and `rawflow serve` both call it; it holds no
//! Tauri code and no photo, file or sync rule (those live in `rawflow-core`).
//!
//! - `commands`: the plain command functions and `AppState`
//! - `card`: the v1 card commands (import, cull, back up, free the card), re-exported by `commands`
//! - `models`: the optional model downloads, re-exported by `commands`
//! - `registry`: the one command table (`commands()`, `dispatch`, the table macro for the Tauri wrappers)
//! - `jobs`: `JobTable`, jobs, events; `error`: `IpcError` and the code registry
//! - `log`: the rotating log file
//! - `serve` (feature `serve`): the serve wire types and the frame ring

// The two `unsafe` items are in the frame ring (S14 §2.5 item 12); only they carry an `allow`.
#![deny(unsafe_code)]

pub mod card;
pub mod commands;
pub mod error;
pub mod jobs;
pub mod log;
pub mod models;
pub mod registry;
#[cfg(feature = "serve")]
pub mod serve;

pub use registry::{commands, dispatch, CommandInfo, Kind, Reply};

use std::time::Duration;

/// S09 §2 item 10: how long quit waits for running jobs to stop between items.
pub const QUIT_WAIT: Duration = Duration::from_secs(10);

/// Quit with jobs running: sets every cancel flag and waits up to `limit`. True when none is left;
/// a job still running is abandoned and its next run resumes (S04, S07, S08).
pub fn wind_down(jobs: &jobs::JobTable, limit: Duration) -> bool {
    jobs.cancel_all();
    jobs.wait_idle(limit)
}
