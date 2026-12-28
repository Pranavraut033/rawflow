// SPDX-License-Identifier: GPL-3.0-or-later
//! rawflow core library: everything the CLI (and later the app) does lives here.

pub mod auto;
pub mod backup;
pub mod card;
pub mod cloud;
pub mod cull;
pub mod details;
pub mod edit;
pub mod exif;
pub mod export;
pub mod faces;
#[cfg(feature = "failpoints")]
pub mod failpoint;
pub mod freecard;
pub mod geometry;
pub mod index;
pub mod lens;
pub mod level;
pub mod library;
pub mod local;
pub mod look;
pub mod lut;
pub mod mem;
pub mod migrate;
pub mod models;
pub mod notes;
pub mod preset;
pub mod presets;
pub mod preview;
pub mod render;
pub mod retouch;
pub mod scene;
pub mod share;
pub mod shoot;
pub mod subject;
pub mod text;
pub mod tiff;
pub mod trips;
pub mod workflow;

/// Test-only failpoint (S11 §2.2; see `failpoint` with the `failpoints` feature). Expands to nothing without the `failpoints` feature.
#[macro_export]
macro_rules! failpoint {
    ($name:literal) => {{
        #[cfg(feature = "failpoints")]
        {
            let _ = $crate::failpoint::hit($name);
        }
    }};
    ($name:literal, $err:expr) => {{
        #[cfg(feature = "failpoints")]
        {
            if $crate::failpoint::hit($name) {
                return Err($err.into());
            }
        }
    }};
}
