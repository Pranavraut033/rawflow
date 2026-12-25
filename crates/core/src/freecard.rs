// SPDX-License-Identifier: GPL-3.0-or-later
//! Free the card (SPEC §3c): the only operation that deletes. Two steps:
//! `plan` lists exactly the card files that are backed up and verified; `apply` re-checks every
//! one (re-hash the card file, re-verify each remote copy) and deletes only if nothing changed
//! and a human confirmed. There is no force switch.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::backup::{self, CardFile, Kind};
use crate::cloud::in_icloud;
use crate::index::Index;
use crate::library::Progress;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Copy {
    pub remote: String,
    pub remote_path: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanFile {
    pub card_path: String,
    pub size: u64,
    pub blake3: String,
    pub kind: Kind,
    pub photo: Option<String>,
    /// Verified copies; empty only for a reject the user chose to delete without backup.
    pub copies: Vec<Copy>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub schema: u32,
    pub id: String,
    pub shoot: String,
    pub files: Vec<PlanFile>,
    pub bytes: u64,
    /// Recorded so `apply` can re-derive the plan from the index.
    pub rejects_without_backup: bool,
    pub skipped: Vec<Skip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skip {
    pub card_path: String,
    pub why: String,
}

pub fn plans_dir() -> PathBuf {
    crate::shoot::data_dir().join("plans")
}

/// List what may be deleted now. Writes the plan to `plans/<id>.json`.
pub fn plan(ix: &Index, shoot: &str, rejects_without_backup: bool) -> Result<Plan, Error> {
    let p = derive(ix, shoot, rejects_without_backup)?;
    std::fs::create_dir_all(plans_dir())?;
    std::fs::write(
        plans_dir().join(format!("{}.json", p.id)),
        serde_json::to_string_pretty(&p)?,
    )?;
    Ok(p)
}

fn plan_id(files: &[PlanFile]) -> Result<String, Error> {
    Ok(blake3::hash(serde_json::to_string(files)?.as_bytes())
        .to_hex()
        .chars()
        .take(16)
        .collect())
}

/// The plan the index gives right now (nothing written).
fn derive(ix: &Index, shoot: &str, rejects_without_backup: bool) -> Result<Plan, Error> {
    derive_from(ix, shoot, &backup::card_files(ix)?, rejects_without_backup)
}

/// `derive` with the trip's card files in hand.
pub(crate) fn derive_from(
    ix: &Index,
    shoot: &str,
    all: &[CardFile],
    rejects_without_backup: bool,
) -> Result<Plan, Error> {
    let mut copies: BTreeMap<String, Vec<Copy>> = BTreeMap::new();
    for b in ix.backups()? {
        if b.state == "verified" {
            copies.entry(b.card_path).or_default().push(Copy {
                remote: b.remote,
                remote_path: b.remote_path,
                method: b.method.unwrap_or_default(),
            });
        }
    }
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for f in all {
        let why = eligible(f, copies.get(&f.card_path), rejects_without_backup);
        match why {
            Ok(()) => files.push(PlanFile {
                card_path: f.card_path.clone(),
                size: f.size,
                blake3: f.blake3.clone().unwrap_or_default(),
                kind: f.kind,
                photo: f.photo.clone(),
                copies: copies.get(&f.card_path).cloned().unwrap_or_default(),
            }),
            Err(why) => skipped.push(Skip {
                card_path: f.card_path.clone(),
                why,
            }),
        }
    }
    // A RAW+JPG pair is one photo (SPEC §3): both go, or neither.
    let skipped_photos: BTreeSet<String> = all
        .iter()
        .filter(|f| skipped.iter().any(|s| s.card_path == f.card_path))
        .filter_map(|f| f.photo.clone())
        .collect();
    let (keep, pair_skips): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|f| f.photo.as_ref().is_none_or(|p| !skipped_photos.contains(p)));
    skipped.extend(pair_skips.into_iter().map(|f| Skip {
        card_path: f.card_path,
        why: "its RAW+JPG partner can't be freed yet".into(),
    }));
    let files = keep;
    let bytes = files.iter().map(|f| f.size).sum();
    Ok(Plan {
        schema: 1,
        id: plan_id(&files)?,
        shoot: shoot.into(),
        files,
        bytes,
        rejects_without_backup,
        skipped,
    })
}

fn eligible(
    f: &CardFile,
    copies: Option<&Vec<Copy>>,
    rejects_without_backup: bool,
) -> Result<(), String> {
    let on_card = std::fs::metadata(&f.card_path)
        .map_err(|_| "not on the card (already freed?)".to_string())?;
    if on_card.len() != f.size {
        return Err("size on the card differs from import".into());
    }
    if f.blake3.is_none() {
        return Err("no hash recorded (back it up first)".into());
    }
    if copies.is_some_and(|c| !c.is_empty()) {
        return Ok(());
    }
    if f.reject && rejects_without_backup {
        return Ok(()); // the user chose to delete rejects without a backup (SPEC §3 "Rejects")
    }
    Err(if f.reject {
        "reject not backed up (back up with --rejects, or plan with --rejects-without-backup)"
            .into()
    } else {
        "no verified backup yet".into()
    })
}

/// Prefix of the index's `meta` keys that record a card file `apply` deleted.
pub(crate) const FREED_KEY: &str = "freed:";

/// The card was freed: every file of the kept photos was deleted by `apply` and is not on the card now.
pub fn freed(ix: &Index, files: &[CardFile]) -> Result<bool, Error> {
    let gone: BTreeSet<String> = ix.meta_keys(FREED_KEY)?.into_iter().collect();
    let mut kept = files
        .iter()
        .filter(|f| f.kind != Kind::Video && !f.reject)
        .peekable();
    Ok(kept.peek().is_some()
        && kept.all(|f| {
            gone.contains(&format!("{FREED_KEY}{}", f.card_path))
                && !Path::new(&f.card_path).exists()
        }))
}

/// Delete every saved plan of `shoot` (its trip was renamed or merged away, S13 §3.3–3.4);
/// results of applied plans stay. Returns how many were deleted.
pub fn delete_plans(shoot: &str) -> Result<u64, Error> {
    let rd = match std::fs::read_dir(plans_dir()) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut n = 0;
    for e in rd {
        let p = e?.path();
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
        let Some(id) = name.as_deref().and_then(|n| n.strip_suffix(".json")) else {
            continue;
        };
        if id.contains('.') {
            continue; // `<id>.result.json`
        }
        let Ok(plan) = std::fs::read_to_string(&p)
            .map_err(Error::from)
            .and_then(|t| serde_json::from_str::<Plan>(&t).map_err(Error::from))
        else {
            continue; // not a plan we can read: leave it
        };
        if plan.shoot == shoot {
            std::fs::remove_file(&p)?;
            n += 1;
        }
    }
    Ok(n)
}

pub fn load(id: &str) -> Result<Plan, Error> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("bad plan id {id}").into());
    }
    let p = plans_dir().join(format!("{id}.json"));
    let plan: Plan = serde_json::from_str(
        &std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?,
    )?;
    if plan.id != id || plan_id(&plan.files)? != id {
        return Err("plan file was changed after it was written".into());
    }
    Ok(plan)
}

/// Everything that must still hold before deleting. Empty = safe to delete.
/// The index must give the very same plan (a reject set back to keep, a new cull flag or a
/// lost backup all refuse); then every card file is re-hashed and every copy re-verified
/// against the card file itself.
pub fn precheck(ix: &Index, plan: &Plan) -> Result<Vec<Skip>, Error> {
    let now = derive(ix, &plan.shoot, plan.rejects_without_backup)?;
    if now.id != plan.id {
        let was: BTreeSet<&str> = plan.files.iter().map(|f| f.card_path.as_str()).collect();
        let is: BTreeSet<&str> = now.files.iter().map(|f| f.card_path.as_str()).collect();
        let mut problems: Vec<Skip> = was
            .symmetric_difference(&is)
            .map(|p| Skip {
                card_path: p.to_string(),
                why: "the index changed since the plan (flag, backup or import)".into(),
            })
            .collect();
        if problems.is_empty() {
            problems.push(Skip {
                card_path: String::new(),
                why: "the index changed since the plan (copies or hashes)".into(),
            });
        }
        return Ok(problems);
    }
    let mut problems = Vec::new();
    for f in &plan.files {
        let p = Path::new(&f.card_path);
        let why = match std::fs::metadata(p) {
            Err(_) => Some("gone from the card".to_string()),
            Ok(m) if m.len() != f.size => Some("size changed".into()),
            Ok(_) => match crate::shoot::hash_file(p) {
                Ok(h) if h == f.blake3 => None,
                Ok(_) => Some("content changed (hash differs)".into()),
                Err(e) => Some(format!("can't read: {e}")),
            },
        };
        if let Some(why) = why {
            problems.push(Skip {
                card_path: f.card_path.clone(),
                why,
            });
        }
    }
    // Remote copies, verified again against the card file: group by (remote, folder, card dir).
    type Key = (String, String, PathBuf); // (remote, remote folder, card folder)
    let trip: BTreeMap<String, PathBuf> = backup::card_files(ix)?
        .into_iter()
        .map(|f| (f.card_path, f.local))
        .collect();
    let mut groups: BTreeMap<Key, Vec<(&PlanFile, String)>> = BTreeMap::new();
    let stage = backup::Staging::new()?;
    for (i, f) in plan.files.iter().enumerate() {
        for (j, c) in f.copies.iter().enumerate() {
            if c.remote.starts_with("local:") {
                let ok =
                    crate::shoot::hash_file(Path::new(&c.remote_path)).is_ok_and(|h| h == f.blake3);
                if !ok {
                    problems.push(Skip {
                        card_path: f.card_path.clone(),
                        why: format!("local copy {} missing or changed", c.remote_path),
                    });
                }
                continue;
            }
            let (folder, name) = c
                .remote_path
                .rsplit_once('/')
                .unwrap_or((c.remote_path.as_str(), ""));
            let named = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy() == name);
            let card = Path::new(&f.card_path);
            // `verify` compares files of one name. A photo imported under another name is compared through the
            // trip's copy, once that has the hash the card file was just checked against; a video, which has no copy
            // in the trip, through a link to the card file.
            if f.kind == Kind::Video && !named(card) {
                let dir = backup::linked(&stage.0.join(format!("{i}-{j}")), card, name)?;
                groups
                    .entry((c.remote.clone(), folder.to_string(), dir))
                    .or_default()
                    .push((f, name.to_string()));
                continue;
            }
            let same = if named(card) {
                Some(card)
            } else {
                trip.get(&f.card_path)
                    .map(PathBuf::as_path)
                    .filter(|p| named(p) && crate::shoot::hash_file(p).is_ok_and(|h| h == f.blake3))
            };
            let Some(same) = same else {
                problems.push(Skip {
                    card_path: f.card_path.clone(),
                    why: format!(
                        "remote name {name} differs from card name, and the trip has no unchanged copy to compare it with"
                    ),
                });
                continue;
            };
            let dir = same.parent().unwrap_or(Path::new("/")).to_path_buf();
            groups
                .entry((c.remote.clone(), folder.to_string(), dir))
                .or_default()
                .push((f, name.to_string()));
        }
    }
    for ((remote, folder, dir), fs) in groups {
        let names: Vec<String> = fs.iter().map(|(_, n)| n.clone()).collect();
        let ok: BTreeSet<String> = match backup::pick_method(&remote)
            .and_then(|m| backup::verify(&dir, &folder, &names, m))
        {
            Ok(v) => v.into_iter().collect(),
            Err(e) => {
                for (f, _) in &fs {
                    problems.push(Skip {
                        card_path: f.card_path.clone(),
                        why: format!("can't verify {remote}: {e}"),
                    });
                }
                continue;
            }
        };
        for (f, n) in fs {
            if !ok.contains(&n) {
                problems.push(Skip {
                    card_path: f.card_path.clone(),
                    why: format!("copy on {remote} no longer verifies"),
                });
            }
        }
    }
    Ok(problems)
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub plan: String,
    pub deleted: Vec<String>,
    pub bytes: u64,
    pub errors: Vec<Skip>,
    /// Stopped between files on request; what was deleted was verified and stays deleted.
    pub cancelled: bool,
}

/// Remotes that would hold the only copy of the plan's files: none when the plan has a
/// `local:` copy outside iCloud Drive, else every remote in it (sorted).
pub fn only_copy(plan: &Plan) -> Vec<String> {
    let copies = || plan.files.iter().flat_map(|f| f.copies.iter());
    if copies().any(|c| c.remote.starts_with("local:") && !in_icloud(&c.remote)) {
        return Vec::new();
    }
    copies()
        .map(|c| match in_icloud(&c.remote) {
            true => "iCloud Drive".to_string(),
            false => c.remote.clone(),
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Delete exactly the plan's files. Call only after `precheck` returned nothing and a human
/// confirmed; this re-runs `precheck` itself anyway and refuses on any problem.
pub fn apply(ix: &Index, plan: &Plan) -> Result<Result<Outcome, Vec<Skip>>, Error> {
    apply_with(ix, plan, &|_| {}, &AtomicBool::new(false))
}

/// `apply` with progress per deleted file and a cancel flag checked after the precheck and
/// between files. The precheck (re-hash every card file, re-verify every remote copy) is not
/// interruptible, so cancel waits for it; cancelled → `Ok` with `cancelled: true`.
pub fn apply_with(
    ix: &Index,
    plan: &Plan,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Result<Outcome, Vec<Skip>>, Error> {
    let problems = precheck(ix, plan)?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let mut out = Outcome {
        plan: plan.id.clone(),
        deleted: Vec::new(),
        bytes: 0,
        errors: Vec::new(),
        cancelled: false,
    };
    let total = plan.files.len() as u64;
    for f in &plan.files {
        // First pass is the "after the precheck, before any delete" check.
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        match std::fs::remove_file(&f.card_path) {
            Ok(()) => {
                // the file is gone whatever happens here: a failed note only costs the "Card freed" line
                let key = format!("{FREED_KEY}{}", f.card_path);
                if let Err(e) = ix.set_meta(&key, &crate::library::now()) {
                    log::warn!("noting a freed card file: {e}");
                }
                out.deleted.push(f.card_path.clone());
                out.bytes += f.size;
                progress(Progress {
                    done: out.deleted.len() as u64,
                    total,
                    current: Some(PathBuf::from(&f.card_path)),
                });
            }
            Err(e) => out.errors.push(Skip {
                card_path: f.card_path.clone(),
                why: e.to_string(),
            }),
        }
    }
    std::fs::write(
        plans_dir().join(format!("{}.result.json", plan.id)),
        serde_json::to_string_pretty(&out)?,
    )?;
    Ok(Ok(out))
}
