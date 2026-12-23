// SPDX-License-Identifier: GPL-3.0-or-later
//! What the person wrote about a photo (S04 items 31-34): title, caption, keywords, creator, copyright, keyed by
//! photo hash. The original is never written; an exported JPEG gets them (`exif::app1_with`).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{arg, io_err, state_row, write_tx, Library};
use crate::edit::EditError;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

const MAX_LINE: usize = 200;
const MAX_CAPTION: usize = 2000;
const MAX_KEYWORDS: usize = 50;
const MAX_KEYWORD: usize = 64;

/// Empty text or an empty list means "not given". Every field is required on the wire: a record replaces the
/// stored one whole, so a field left out by mistake must not erase it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PhotoInfo {
    pub title: String,
    pub caption: String,
    pub keywords: Vec<String>,
    pub creator: String,
    pub copyright: String,
}

/// `v` trimmed; `E_ARG` naming the field when it is too long or holds a control character.
pub(super) fn line(name: &str, v: &str, max: usize) -> Result<String, EditError> {
    let v = v.trim();
    if v.chars().count() > max {
        return Err(arg(name, &format!("use at most {max} characters")));
    }
    if v.chars().any(char::is_control) {
        return Err(arg(name, "use one line of plain text"));
    }
    Ok(v.to_string())
}

impl PhotoInfo {
    /// The record as it is stored (S04 item 31): trimmed, empty and repeated keywords dropped, limits checked.
    fn checked(&self) -> Result<Self, EditError> {
        let mut keywords: Vec<String> = Vec::new();
        for k in &self.keywords {
            let k = line("keywords", k, MAX_KEYWORD)?;
            if k.contains(';') {
                return Err(arg("keywords", "a keyword cannot contain a semicolon"));
            }
            if !k.is_empty() && !keywords.contains(&k) {
                keywords.push(k);
            }
            if keywords.len() > MAX_KEYWORDS {
                return Err(arg("keywords", "use at most 50 keywords"));
            }
        }
        Ok(Self {
            title: line("title", &self.title, MAX_LINE)?,
            caption: line("caption", &self.caption, MAX_CAPTION)?,
            keywords,
            creator: line("creator", &self.creator, MAX_LINE)?,
            copyright: line("copyright", &self.copyright, MAX_LINE)?,
        })
    }
}

pub(super) fn stored(c: &Connection, hash: &str) -> Result<PhotoInfo, EditError> {
    let row = c
        .query_row(
            "SELECT title, caption, keywords, creator, copyright FROM photo_info WHERE hash = ?1",
            [hash],
            |r| {
                let keywords: String = r.get(2)?;
                Ok((
                    PhotoInfo {
                        title: r.get(0)?,
                        caption: r.get(1)?,
                        keywords: Vec::new(),
                        creator: r.get(3)?,
                        copyright: r.get(4)?,
                    },
                    keywords,
                ))
            },
        )
        .optional()?;
    let Some((info, keywords)) = row else {
        return Ok(PhotoInfo::default());
    };
    let keywords = serde_json::from_str(&keywords).map_err(io_err)?;
    Ok(PhotoInfo { keywords, ..info })
}

impl Library {
    /// Empty when nothing was written about the photo; `E_PHOTO_UNKNOWN` for a hash the library does not hold.
    pub fn info_get(&self, hash: &str) -> Result<PhotoInfo, EditError> {
        self.with(|c| {
            state_row(c, hash)?;
            stored(c, hash)
        })
    }

    /// Replaces the whole record; an empty one deletes the row. A real change makes the photo's exported JPEGs
    /// that carry metadata read as changed (edit hash NULL, as S08 `repair` does), so the next export rewrites them.
    /// `writing` rows too: `repair` may later mark one done.
    pub fn info_set(&self, hash: &str, info: &PhotoInfo) -> Result<(), EditError> {
        self.with(|c| {
            let tx = write_tx(c)?;
            write(&tx, hash, info)?;
            tx.commit()?;
            Ok(())
        })
    }
}

/// `info_set` inside a transaction.
pub(super) fn write(tx: &Transaction, hash: &str, info: &PhotoInfo) -> Result<(), EditError> {
    let info = info.checked()?;
    let keywords = serde_json::to_string(&info.keywords).map_err(io_err)?;
    state_row(tx, hash)?;
    if stored(tx, hash)? == info {
        return Ok(());
    }
    if info == PhotoInfo::default() {
        tx.execute("DELETE FROM photo_info WHERE hash = ?1", [hash])?;
    } else {
        tx.execute(
            "INSERT INTO photo_info(hash, title, caption, keywords, creator, copyright)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(hash) DO UPDATE SET title = excluded.title, caption = excluded.caption,
               keywords = excluded.keywords, creator = excluded.creator, copyright = excluded.copyright",
            params![
                hash,
                info.title,
                info.caption,
                keywords,
                info.creator,
                info.copyright
            ],
        )?;
    }
    tx.execute(
        "UPDATE exports SET edit_hash = NULL WHERE hash = ?1
           AND COALESCE(format, 'jpeg') = 'jpeg' AND COALESCE(metadata, 'all') != 'none'",
        [hash],
    )?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// S04-A60: whatever is typed, the result is a record inside every limit that checks to itself, or `E_ARG`.
    #[test]
    fn s04_a60_checked_property() {
        let mut seed = 0x5eed_u64;
        let mut below = |n: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        let (mut ok, mut refused) = (0, 0);
        for _ in 0..3000 {
            // mostly plain characters, now and then one that is refused, lengths around each limit
            let mut word = |max: u64| -> String {
                let long = below(12) == 0;
                let n = if long { max - 1 + below(4) } else { below(6) };
                (0..n)
                    .map(|_| match below(4000) {
                        0 => '\u{7}',
                        1 => ';',
                        x => ['a', 'b', ' ', 'é', '写', '😀'][(x % 6) as usize],
                    })
                    .collect()
            };
            let n = word(60).len() % 60;
            let raw = PhotoInfo {
                title: word(200),
                caption: word(2000),
                keywords: (0..n).map(|_| word(64)).collect(),
                creator: word(200),
                copyright: word(200),
            };
            match raw.checked() {
                Ok(i) => {
                    ok += 1;
                    assert_eq!(i.checked().unwrap(), i, "idempotent");
                    let len = |s: &String| s.chars().count();
                    assert!([&i.title, &i.creator, &i.copyright]
                        .iter()
                        .all(|s| len(s) <= 200));
                    assert!(len(&i.caption) <= 2000 && i.keywords.len() <= 50);
                    assert!(i
                        .keywords
                        .iter()
                        .all(|k| (1..=64).contains(&len(k)) && !k.contains(';')));
                    let all = [&i.title, &i.caption, &i.creator, &i.copyright];
                    assert!(all
                        .into_iter()
                        .chain(&i.keywords)
                        .all(|s| { s.trim() == s && !s.chars().any(char::is_control) }));
                }
                Err(e) => {
                    refused += 1;
                    assert_eq!(e.code(), "E_ARG");
                }
            }
        }
        assert!(ok > 100 && refused > 100, "{ok} ok, {refused} refused");
    }

    #[test]
    fn s04_a60_limits_are_exact() {
        let with = |f: &dyn Fn(&mut PhotoInfo)| {
            let mut i = PhotoInfo::default();
            f(&mut i);
            i.checked()
        };
        let many = |n: usize| (0..n).map(|k| format!("k{k}")).collect::<Vec<_>>();
        assert!(with(&|i| i.title = "é".repeat(200)).is_ok());
        assert!(with(&|i| i.title = "é".repeat(201)).is_err());
        assert!(with(&|i| i.creator = "x".repeat(201)).is_err());
        assert!(with(&|i| i.copyright = "x".repeat(201)).is_err());
        assert!(with(&|i| i.caption = "x".repeat(2000)).is_ok());
        assert!(with(&|i| i.caption = "x".repeat(2001)).is_err());
        assert!(with(&|i| i.caption = "two\nlines".to_string()).is_err());
        assert!(with(&|i| i.keywords = many(50)).is_ok());
        assert!(with(&|i| i.keywords = many(51)).is_err());
        assert!(with(&|i| i.keywords = vec!["x".repeat(64)]).is_ok());
        assert!(with(&|i| i.keywords = vec!["x".repeat(65)]).is_err());
        assert!(with(&|i| i.keywords = vec!["a;b".to_string()]).is_err());
        let i = with(&|i| i.keywords = [" b ", "", "a", "b"].map(String::from).to_vec()).unwrap();
        assert_eq!(
            i.keywords,
            ["b", "a"],
            "order kept, empty and repeated dropped"
        );
    }
}
