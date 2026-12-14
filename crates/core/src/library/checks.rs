// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-photo focus checks (the cull measurement) cached in the library, keyed by photo hash.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{now, Library};
use crate::cull;
use crate::edit::EditError;
use rusqlite::{params, OptionalExtension};
use std::collections::BTreeMap;

/// Bump when `cull::Suggestion`, `cull::Tuning` or the detectors change: rows of another version
/// read as not checked, so the photo is measured again.
pub const CHECK_VERSION: i64 = 1;

/// A stored row that no longer parses is treated as not checked (measured again on open).
fn parse(json: &str) -> Option<cull::Suggestion> {
    serde_json::from_str(json).ok()
}

impl Library {
    pub fn photo_check(&self, hash: &str) -> Result<Option<cull::Suggestion>, EditError> {
        self.with(|c| {
            let raw: Option<String> = c
                .query_row(
                    "SELECT suggestion FROM photo_checks WHERE hash = ?1 AND v = ?2",
                    params![hash, CHECK_VERSION],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(raw.and_then(|s| parse(&s)))
        })
    }

    /// Only the hashes that have a stored check.
    pub fn photo_checks(
        &self,
        hashes: &[String],
    ) -> Result<BTreeMap<String, cull::Suggestion>, EditError> {
        self.with(|c| {
            let mut q =
                c.prepare("SELECT suggestion FROM photo_checks WHERE hash = ?1 AND v = ?2")?;
            let mut out = BTreeMap::new();
            for h in hashes {
                let raw: Option<String> = q
                    .query_row(params![h, CHECK_VERSION], |r| r.get(0))
                    .optional()?;
                if let Some(s) = raw.and_then(|s| parse(&s)) {
                    out.insert(h.clone(), s);
                }
            }
            Ok(out)
        })
    }

    pub fn put_photo_check(&self, hash: &str, s: &cull::Suggestion) -> Result<(), EditError> {
        self.put_photo_checks(&[(hash, s)])
    }

    /// Upserts many checks in one transaction (a cull stores a whole shoot).
    pub fn put_photo_checks(&self, rows: &[(&str, &cull::Suggestion)]) -> Result<(), EditError> {
        let rows = rows
            .iter()
            .map(|(h, s)| Ok((*h, serde_json::to_string(s)?)))
            .collect::<Result<Vec<_>, serde_json::Error>>()
            .map_err(|e| EditError::LibraryIo {
                cause: e.to_string(),
            })?;
        let at = now();
        self.with(|c| {
            let tx = c.transaction()?;
            {
                let mut q = tx.prepare(
                    "INSERT INTO photo_checks(hash, v, suggestion, measured_at) VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(hash) DO UPDATE SET v = excluded.v, suggestion = excluded.suggestion,
                     measured_at = excluded.measured_at",
                )?;
                for (h, json) in &rows {
                    q.execute(params![h, CHECK_VERSION, json, at])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The stored check, else measures this one photo and stores it. A stored check is never
    /// replaced here: a cull's result has burst context that one frame alone does not. Without
    /// the `clip` feature there is nothing to measure: `Ok(None)`.
    #[cfg_attr(not(feature = "clip"), allow(unused_variables))]
    pub fn measure_photo(&self, hash: &str) -> Result<Option<cull::Suggestion>, EditError> {
        if let Some(s) = self.photo_check(hash)? {
            return Ok(Some(s));
        }
        #[cfg(feature = "clip")]
        {
            let st = self.state(hash)?;
            let Some(path) = st.paths.iter().find(|p| p.is_file()) else {
                return Err(EditError::FileUnreadable {
                    path: st
                        .paths
                        .first()
                        .map_or_else(|| hash.to_string(), |p| p.to_string_lossy().into_owned()),
                    cause: "the original is not on disk".to_string(),
                });
            };
            let t = cull::Tuning::default();
            let m = cull::measure(hash, path, &t).map_err(|cause| EditError::FileUnreadable {
                path: path.to_string_lossy().into_owned(),
                cause,
            })?;
            let s = cull::decide(&[m], &t).into_iter().next();
            if let Some(s) = &s {
                self.put_photo_check(hash, s)?;
            }
            Ok(s)
        }
        #[cfg(not(feature = "clip"))]
        Ok(None)
    }
}
