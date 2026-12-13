// SPDX-License-Identifier: GPL-3.0-or-later
//! `rawflow serve` (S14 §3.5): the front door only. It opens the log and `AppState`, runs
//! `api::serve::run` on stdin and stdout, and maps the result to an exit code. Every protocol rule
//! lives in `crates/api` (S14 §2.1 item 5).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs::{self, OpenOptions};
use std::io::{self, BufReader};
#[cfg(feature = "schema")]
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use api::commands::AppState;
use rawflow_core::shoot;

/// The flags of `rawflow serve` (S14 §3.5). `--schema` exists only in a `schema` build; elsewhere
/// clap answers it as an unknown flag (usage error, exit 2).
#[derive(clap::Args)]
pub struct ServeArgs {
    /// Write the JSON Schema of the serve protocol to this file and exit (S14 §2.10).
    #[cfg(feature = "schema")]
    #[arg(long, value_name = "PATH")]
    schema: Option<PathBuf>,
}

pub fn main(args: &ServeArgs) -> ExitCode {
    #[cfg(feature = "schema")]
    if let Some(path) = &args.schema {
        return write_schema(path);
    }
    #[cfg(not(feature = "schema"))]
    let _ = args;

    let logs = shoot::data_dir().join("logs");
    api::log::init(&logs);
    // A log that cannot open does not stop serve (S14 §2.8 item 2): one stderr line, then later
    // log lines are dropped.
    let opened = fs::create_dir_all(&logs).and_then(|()| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(logs.join("rawflow.log"))
    });
    if let Err(e) = opened {
        eprintln!(
            "rawflow serve: cannot open the log in {}: {e}",
            logs.display()
        );
    }

    // Before any thread starts: a panic outside a command's guard reaches the log too (§2.8 item 1).
    api::serve::install_panic_hook();

    let state = Arc::new(AppState::open_default());
    let input = BufReader::new(io::stdin());
    match api::serve::run(state, input, io::stdout(), &api::serve::ring_dir()) {
        Ok(api::serve::Exit::Eof) => ExitCode::SUCCESS,
        Ok(api::serve::Exit::WriteError) => ExitCode::from(1),
        Err(e) => {
            api::log::bug("E_INTERNAL", &format!("serve could not start: {e}"));
            eprintln!("rawflow serve: {e}");
            ExitCode::from(1)
        }
    }
}

/// `--schema <path>`: the schema document, byte for byte as the drift test reads it; exit 1 when
/// the file cannot be written (S14 §3.5).
#[cfg(feature = "schema")]
fn write_schema(path: &std::path::Path) -> ExitCode {
    match fs::write(path, api::serve::schema::text()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "rawflow serve: cannot write the schema to {}: {e}",
                path.display()
            );
            ExitCode::from(1)
        }
    }
}
