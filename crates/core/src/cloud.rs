// SPDX-License-Identifier: GPL-3.0-or-later
//! Cloud accounts: signing in through rclone, the places a backup can go, and Google Photos albums.
//!
//! A backup needs a hash of every copy (SPEC §3c), so only providers that report one are offered for it. iCloud
//! Drive has none in rclone; its folder on the Mac is used instead, where a copy is hashed like any local one.
//! Google Photos gives no hash either: it takes exports only, and an upload there never counts as a backup.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::backup::{rclone, tempfile_in_data, Dest, Error};
use crate::export::ExportFormat;
use crate::library::{ExportRow, ExportRowState, Hash, Library, Progress};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a sign-in waits for the person in the browser.
const SIGN_IN: Duration = Duration::from_secs(300);
/// Files per rclone call of an album upload: progress and cancel come between calls.
const BATCH: usize = 20;

/// A provider rawflow can sign in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudProvider"))]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(rename = "CloudProvider")
)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    GoogleDrive,
    Onedrive,
    Dropbox,
    Box,
    Pcloud,
    GooglePhotos,
}

impl Provider {
    pub const ALL: [Provider; 6] = [
        Self::GoogleDrive,
        Self::Onedrive,
        Self::Dropbox,
        Self::Box,
        Self::Pcloud,
        Self::GooglePhotos,
    ];

    /// rclone's name of the backend.
    fn kind(self) -> &'static str {
        match self {
            Self::GoogleDrive => "drive",
            Self::Onedrive => "onedrive",
            Self::Dropbox => "dropbox",
            Self::Box => "box",
            Self::Pcloud => "pcloud",
            Self::GooglePhotos => "gphotos",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleDrive => "Google Drive",
            Self::Onedrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::Box => "Box",
            Self::Pcloud => "pCloud",
            Self::GooglePhotos => "Google Photos",
        }
    }

    /// The provider of a remote's type as rclone lists it: a Google Photos remote made in rclone's own setup has the long name.
    fn of(kind: &str) -> Option<Self> {
        match kind {
            "google photos" => Some(Self::GooglePhotos),
            k => Self::ALL.into_iter().find(|p| p.kind() == k),
        }
    }

    fn google(self) -> bool {
        matches!(self, Self::GoogleDrive | Self::GooglePhotos)
    }
}

/// An account rclone knows, made here or by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudAccount"))]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(rename = "CloudAccount")
)]
pub struct Account {
    /// rclone's name of the remote, without the colon.
    pub name: String,
    /// The provider's name, or rclone's for one rawflow has no sign-in for (`crypt`, `sftp`).
    pub label: String,
    pub provider: Option<Provider>,
    /// Where a backup to it goes; none for Google Photos, and for a remote only its owner knows the right folder of.
    pub backup: Option<Dest>,
}

/// Every cloud place this computer has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CloudPlaces {
    pub accounts: Vec<Account>,
    /// Why the accounts could not be read (no rclone, a locked config); iCloud Drive does not need them.
    pub error: Option<String>,
    /// rawflow's folder in iCloud Drive, when this Mac has iCloud Drive on. macOS uploads what is in it.
    pub icloud: Option<Dest>,
}

/// What an album upload did. "Uploaded" is rclone's word, not a hash check: never a backup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AlbumReport {
    /// The album's name as Google Photos shows it.
    pub album: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub uploaded: u64,
    /// The same picture was in the album before.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub already_there: u64,
    /// Files that are no JPEG.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub left_out: u64,
    /// File and why.
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

/// rclone without a terminal: it never waits for a config password.
fn cmd() -> Command {
    let mut c = Command::new(rclone());
    c.arg("--ask-password=false").stdin(Stdio::null());
    c
}

fn no_rclone(e: std::io::Error) -> Error {
    match e.kind() {
        std::io::ErrorKind::NotFound => {
            "rclone is not installed. Install it with: brew install rclone".into()
        }
        _ => e.into(),
    }
}

/// rclone's last line on stderr. Its stdout can hold a token and is never quoted.
fn last_line(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .last()
        .unwrap_or("rclone failed")
        .to_string()
}

fn ok(o: Output) -> Result<Output, Error> {
    match o.status.success() {
        true => Ok(o),
        false => Err(last_line(&o.stderr).into()),
    }
}

/// Every remote rclone has. `listremotes` gives names and types only, unlike `config dump`, which has the tokens.
pub fn accounts() -> Result<Vec<Account>, Error> {
    #[derive(Deserialize)]
    struct Row {
        name: String,
        #[serde(rename = "type")]
        kind: String,
    }
    let o = ok(cmd()
        .args(["listremotes", "--json"])
        .output()
        .map_err(no_rclone)?)?;
    let rows: Vec<Row> = serde_json::from_slice(&o.stdout)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let provider = Provider::of(&r.kind);
            Account {
                label: provider.map_or(r.kind, |p| p.label().into()),
                backup: provider
                    .filter(|p| *p != Provider::GooglePhotos)
                    .map(|_| Dest::Remote(format!("{}:rawflow", r.name))),
                provider,
                name: r.name,
            }
        })
        .collect())
}

const ICLOUD: &str = "Library/Mobile Documents/com~apple~CloudDocs";

pub fn places() -> CloudPlaces {
    let drive = crate::shoot::home().join(ICLOUD);
    let (accounts, error) = match accounts() {
        Ok(a) => (a, None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    CloudPlaces {
        accounts,
        error,
        icloud: drive.is_dir().then(|| Dest::Local(drive.join("rawflow"))),
    }
}

/// A backup key (`local:<dir>`) inside iCloud Drive: macOS may keep that file only in the cloud.
pub(crate) fn in_icloud(key: &str) -> bool {
    key.starts_with("local:") && key.contains(ICLOUD)
}

/// Signs in to `provider`: rclone opens the browser and waits. The account gets a new name, so no remote the person
/// already has is replaced. A sign-in that fails, is stopped or takes too long leaves nothing behind.
///
/// `client` is the person's own OAuth client (id, secret). Without it the one rawflow was built with is used for
/// Google, else rclone's shared one, which Google retires (rclone's docs, read 2026-12-25).
pub fn connect(
    provider: Provider,
    client: Option<(&str, &str)>,
    cancel: &AtomicBool,
) -> Result<Account, Error> {
    // One sign-in at a time, also between the app and the CLI: two would choose the same free name.
    let data = crate::shoot::data_dir();
    std::fs::create_dir_all(&data)?;
    let lock = std::fs::File::create(data.join("cloud.lock"))?;
    if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() {
        return Err("Another sign-in is already waiting in the browser.".into());
    }
    let taken: HashSet<String> = accounts()?.into_iter().map(|a| a.name).collect();
    let base = format!("rawflow-{}", provider.kind());
    let name = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|n| !taken.contains(n))
        .ok_or("no free name")?;
    let built_in = option_env!("RAWFLOW_GOOGLE_CLIENT_ID")
        .zip(option_env!("RAWFLOW_GOOGLE_CLIENT_SECRET"))
        .filter(|_| provider.google());
    let r = sign_in(provider, &name, client.or(built_in), cancel);
    if r.is_err() {
        // ours: the name was free when we started
        let _ = cmd().args(["config", "delete", &name]).output();
    }
    r
}

/// `client`'s secret is on rclone's command line while the browser is open: `config create` has no other way in. For an
/// installed app Google does not treat it as a secret.
fn sign_in(
    provider: Provider,
    name: &str,
    client: Option<(&str, &str)>,
    cancel: &AtomicBool,
) -> Result<Account, Error> {
    let end = Instant::now() + SIGN_IN;
    let mut c = cmd();
    c.args(["config", "create", name, provider.kind()]);
    if provider == Provider::GoogleDrive {
        c.arg("scope=drive.file"); // only what rawflow puts there (SPEC decision 4)
    }
    if let Some((id, secret)) = client {
        c.arg(format!("client_id={id}"))
            .arg(format!("client_secret={secret}"));
    }
    wait(c, end, cancel)?;
    // the account answers
    let mut c = cmd();
    c.args(["lsf", "--max-depth", "1", "--retries", "1"])
        .arg(format!("{name}:"));
    wait(c, end, cancel)?;
    accounts()?
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| "the account was not saved".into())
}

/// Runs a step of a sign-in until it ends, `end` passes or it is cancelled. Its stdout may hold the token: dropped.
fn wait(mut c: Command, end: Instant, cancel: &AtomicBool) -> Result<(), Error> {
    let mut child = c
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(no_rclone)?;
    while child.try_wait()?.is_none() {
        let stop = match () {
            () if cancel.load(Ordering::Relaxed) => "The sign-in was stopped.",
            () if Instant::now() > end => "Nobody signed in within 5 minutes. Try again.",
            () => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(stop.into());
    }
    ok(child.wait_with_output()?).map(|_| ())
}

/// `name` as an album: "/" would nest albums. None when nothing is left to call it.
fn album_name(name: &str) -> Option<String> {
    let n: String = name
        .chars()
        .map(|c| if c == '/' || c.is_control() { '-' } else { c })
        .collect();
    let n = n.trim();
    (!n.trim_matches('.').is_empty()).then(|| n.to_string())
}

/// The 8 hex digits `upload_album` put at the end of a file's name.
fn tag(name: &str) -> Option<&str> {
    let (_, t) = name.strip_suffix(".jpg")?.rsplit_once('-')?;
    (t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit())).then_some(t)
}

/// The tags of the pictures in the album; none when it does not exist yet.
fn in_album(dst: &str) -> Result<HashSet<String>, Error> {
    let o = cmd().args(["lsf", "--files-only", dst]).output()?;
    if o.status.code() == Some(3) {
        return Ok(HashSet::new()); // directory not found
    }
    let o = ok(o)?;
    Ok(String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(tag)
        .map(String::from)
        .collect())
}

/// The JPEGs exported from `photos` into `folder` that are still there: of each photo's version the newest. Not only those of
/// the last run, so what an earlier upload missed goes with the next one.
pub fn album_files(lib: &Library, photos: &[Hash], folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let folder = std::fs::canonicalize(folder)?;
    let mut out = Vec::new();
    for h in photos {
        let mut newest: BTreeMap<Option<u32>, ExportRow> = BTreeMap::new();
        for r in lib.export_rows_for(h)? {
            let here = r.meta.state == ExportRowState::Done
                && r.meta.format == ExportFormat::Jpeg
                && r.path.starts_with(&folder)
                && r.path.is_file();
            let newer = newest
                .get(&r.meta.slot)
                .is_none_or(|n| n.exported_at < r.exported_at);
            if here && newer {
                newest.insert(r.meta.slot, r);
            }
        }
        out.extend(newest.into_values().map(|r| r.path));
    }
    Ok(out)
}

/// Puts the JPEGs of `files` in the album `album` of the Google Photos account `account`; a new album is made. Google
/// lets an app add only to albums it made itself, so an album made by hand with the same name is not used.
///
/// rclone sees only names there, so each picture is uploaded as `<name>-<8 hex of its BLAKE3>.jpg`: the same picture
/// is not uploaded twice, a changed one is added beside the old.
pub fn upload_album(
    account: &str,
    album: &str,
    files: &[PathBuf],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<AlbumReport, Error> {
    if !accounts()?
        .iter()
        .any(|a| a.name == account && a.provider == Some(Provider::GooglePhotos))
    {
        return Err(format!("{account} is not a Google Photos account").into());
    }
    let album = album_name(album).ok_or("Give the album a name.")?;
    let dst = format!("{account}:album/{album}");
    let mut rep = AlbumReport {
        album,
        ..AlbumReport::default()
    };
    let mut there = in_album(&dst)?;
    let stage = tempfile_in_data("album")?;
    upload_batches(&dst, &stage, files, &mut there, &mut rep, progress, cancel);
    let _ = std::fs::remove_dir_all(&stage); // our own copies
    Ok(rep)
}

/// Every failure is a file's own: what is uploaded already stays in the report.
fn upload_batches(
    dst: &str,
    stage: &Path,
    files: &[PathBuf],
    there: &mut HashSet<String>,
    rep: &mut AlbumReport,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) {
    let mut done = 0;
    for (n, batch) in files.chunks(BATCH).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            return;
        }
        let dir = stage.join(n.to_string());
        let _ = std::fs::create_dir_all(&dir); // without it each copy below fails and says so
        let mut sent: Vec<(String, String)> = Vec::new(); // file, tag
        for f in batch {
            let shown = f.display().to_string();
            let jpeg = f
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
            if !jpeg {
                rep.left_out += 1;
                continue;
            }
            let hash = match crate::shoot::hash_file(f) {
                Ok(h) => h,
                Err(e) => {
                    rep.failed.push((shown, e.to_string()));
                    continue;
                }
            };
            let t: String = hash.chars().take(8).collect();
            if there.contains(&t) {
                rep.already_there += 1;
                continue;
            }
            let stem = f.file_stem().unwrap_or_default().to_string_lossy();
            // the same picture twice in a batch counts with the first
            if !sent.iter().any(|(_, s)| *s == t) {
                if let Err(e) = std::fs::copy(f, dir.join(format!("{stem}-{t}.jpg"))) {
                    rep.failed.push((shown, e.to_string()));
                    continue;
                }
            }
            sent.push((shown, t));
        }
        if !sent.is_empty() {
            let o = cmd()
                .args(["copy", "--ignore-existing"])
                .arg(&dir)
                .arg(dst)
                .output()
                .map_err(no_rclone)
                .and_then(ok);
            // after a failure some may have arrived: the album says which
            let arrived = match &o {
                Ok(_) => sent.iter().map(|(_, t)| t.clone()).collect(),
                Err(_) => in_album(dst).unwrap_or_default(),
            };
            let why = o.err().map(|e| e.to_string()).unwrap_or_default();
            for (file, t) in sent {
                if !arrived.contains(&t) {
                    rep.failed.push((file, why.clone()));
                } else if there.insert(t) {
                    rep.uploaded += 1;
                } else {
                    rep.already_there += 1;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        done += batch.len() as u64;
        progress(Progress {
            done,
            total: files.len() as u64,
            current: batch.last().cloned(),
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn album_names_and_tags() {
        assert_eq!(album_name(" Rome/Day 1 ").as_deref(), Some("Rome-Day 1"));
        assert_eq!(album_name(".."), None);
        assert_eq!(album_name("  "), None);
        assert_eq!(tag("DSC-1-0a1b2c3d.jpg"), Some("0a1b2c3d"));
        assert_eq!(tag("DSC-holidays.jpg"), None);
        assert_eq!(tag("DSC00001.jpg"), None);
    }

    #[test]
    fn icloud_keys() {
        assert!(in_icloud(&format!("local:/Users/x/{ICLOUD}/rawflow")));
        assert!(!in_icloud("local:/Volumes/Disk"));
    }
}
