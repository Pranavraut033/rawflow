// SPDX-License-Identifier: GPL-3.0-or-later
//! Which values of a photo's edit a person set, read from its history (S15 §3.4). Nothing is stored for it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{state_row, Library};
use crate::edit::{value_at, EditError};
use rusqlite::params;
use serde_json::Value;

impl Library {
    /// The fields of `paths` whose value in the photo's edit was not written by Auto: no step with origin `auto`, up to
    /// where undo stands, changed the field to the value it has now. A pasted value counts as the person's, and so does
    /// one whose step is no longer kept.
    pub(crate) fn hand_set<'a>(
        &self,
        hash: &str,
        paths: &[&'a str],
    ) -> Result<Vec<&'a str>, EditError> {
        let parse = |t: &str| serde_json::from_str::<Value>(t).unwrap_or(Value::Null);
        self.with(|c| {
            let st = state_row(c, hash)?;
            let doc = st.doc_json.as_deref().map_or(Value::Null, parse);
            let mut own: Vec<(&str, &Value)> = paths
                .iter()
                .filter_map(|p| Some((*p, value_at(&doc, p)?)))
                .collect();
            if own.is_empty() {
                return Ok(Vec::new());
            }
            let mut stmt = c.prepare(
                "SELECT origin, doc_json FROM history WHERE hash = ?1 AND pinned = 0 AND seq <= ?2 ORDER BY seq DESC",
            )?;
            let mut rows = stmt.query(params![hash, st.cursor.unwrap_or(0)])?;
            // The step after the row being read, when Auto wrote it.
            let mut auto: Option<Value> = None;
            while let Some(row) = rows.next()? {
                let before = parse(&row.get::<_, String>(1)?);
                if let Some(after) = &auto {
                    own.retain(|(p, v)| {
                        value_at(after, p) != Some(*v) || value_at(&before, p) == Some(*v)
                    });
                    if own.is_empty() {
                        break;
                    }
                }
                auto = (row.get::<_, String>(0)? == "auto").then_some(before);
            }
            Ok(own.into_iter().map(|(p, _)| p).collect())
        })
    }
}
