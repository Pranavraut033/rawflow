// SPDX-License-Identifier: GPL-3.0-or-later
//! The `rawflow serve` transport (S14 §2.1 item 5): the JSON-lines envelope, the frame ring and
//! the serve loop ([`run`]).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

pub mod protocol;
pub mod ring;
#[cfg(feature = "schema")]
pub mod schema;
pub mod server;

pub use server::{install_panic_hook, ring_dir, run, Exit, StartError};
