// SPDX-License-Identifier: GPL-3.0-or-later
//! `rawflow` CLI: a thin wrapper over rawflow-core. See docs/cli.md.
//! With --json every command prints exactly one JSON object on stdout
//! (`{"schema":1,"command":…,"ok":…}`); logs go to stderr.
//! Exit codes: 0 ok, 1 error, 2 bad usage, 3 partial failure, 4 refused-unsafe.
//! `rawflow serve` is the exception: it speaks the S14 protocol on stdin/stdout (serve.rs).

#![deny(unsafe_code)]

mod serve;

use clap::{Args, Parser, Subcommand};
use rawflow_core::auto;
use rawflow_core::backup::{BackupParts, Dest};
use rawflow_core::edit::{self, EditError, HueRange, LocalEdit, LocalOp, PartOp, Spot, SpotKind};
use rawflow_core::export::{
    self, ExportError, ExportFormat, ExportSettings, MetadataMode, Resize, Scope,
};
use rawflow_core::level::GuideLine;
use rawflow_core::library::{
    ExportState, FileKind, Flag, ItemKey, Library, Origin, PhotoInfo, Query, Sort, ThumbKind,
};
use rawflow_core::look::EditDoc;
use rawflow_core::lut::Lut;
use rawflow_core::preset::{self, PresetError};
use rawflow_core::presets::{self, PresetState};
use rawflow_core::preview::{Engine, LocalKind, PreviewError};
use rawflow_core::render;
use rawflow_core::share::{self, ExportKind};
use rawflow_core::shoot;
use rawflow_core::trips::{self, TripError, TripSel};
use rawflow_core::workflow;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "rawflow", version, about = "RAW photo shoot workflow")]
struct Cli {
    /// Print one stable JSON object on stdout.
    #[arg(long, global = true)]
    json: bool,
    /// Shoot name (default: most recently used shoot).
    #[arg(long, global = true)]
    shoot: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Copy every photo (RAW, JPEG, PNG, TIFF) under a card or folder into the cache and index it (never modifies the source).
    Import { src: PathBuf },
    /// Counts (total / exported / left / changed); per-photo list with --json.
    Status,
    /// Per-photo slider edits.
    Edit {
        #[command(subcommand)]
        cmd: EditCmd,
    },
    /// Render one photo to a JPEG (for previews and agents).
    Render {
        id: String,
        #[arg(long)]
        out: PathBuf,
        /// Longest edge in pixels.
        #[arg(long)]
        size: Option<u32>,
        /// Preview with this preset instead of the photo's own (nothing is saved).
        #[arg(long)]
        preset: Option<String>,
    },
    /// Batch export to JPEG (or 16-bit TIFF, PNG); `--plan` prints what would be written.
    Export(ExportArgs),
    /// Names for a set of export choices (format, quality, size, location, folder): `export --preset <name>`.
    ExportPresets {
        #[command(subcommand)]
        cmd: ExportPresetsCmd,
    },
    /// One photo as `export` would write it, as a JPEG to look at, with its true file size and an estimate for all.
    ExportSample {
        photo: String,
        #[command(flatten)]
        choices: ExportChoices,
        /// Photos the estimate is for; default every photo `export` would take.
        #[arg(long = "for", num_args = 1..)]
        all: Vec<String>,
    },
    /// One photo by hash, path or `<shoot>/<id>`: state, rating, flag, thumbnail, EXIF.
    Photo {
        #[command(subcommand)]
        cmd: PhotoCmd,
    },
    /// What you wrote about a photo: title, caption, keywords, creator, copyright (exported JPEGs carry it).
    Info {
        #[command(subcommand)]
        cmd: InfoCmd,
    },
    /// Up to five named edits of one photo. The open one is the photo's edit; slots are the numbers `list` prints.
    Versions {
        #[command(subcommand)]
        cmd: VersionsCmd,
    },
    /// Folders of originals: add, scan, hash, query.
    Library {
        #[command(subcommand)]
        cmd: LibraryCmd,
    },
    /// Choose looks (presets) per photo. `look auto` (rules + CLIP) comes in P3.
    Look {
        #[command(subcommand)]
        cmd: LookCmd,
    },
    /// Preset library tooling (also used in CI).
    Presets {
        #[command(subcommand)]
        cmd: PresetsCmd,
    },
    /// Write a local, offline review page (photo + look + reason + ✓/✗) to judge auto looks.
    Review {
        /// HTML file to write; images go to `<name>_files/` next to it.
        #[arg(long)]
        out: PathBuf,
        /// Longest edge of each review image.
        #[arg(long, default_value_t = 1024)]
        size: u32,
        #[arg(long, default_value_t = 3)]
        jobs: usize,
        /// Cull review instead: the grid shows camera previews, mark the frames you'd reject.
        /// Suggestions are hidden so they don't sway you; compare with `cull suggest`.
        #[arg(long)]
        cull: bool,
    },
    /// Keep / reject flags, and suggestions (blur, bursts, faces, blinks) that never change them.
    Cull {
        #[command(subcommand)]
        cmd: CullCmd,
    },
    /// Copy to an rclone remote (or a local folder) and verify every file by hash. Resumable.
    /// `backup runs`, `check` and `restore` work on past backups.
    #[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
    Backup {
        #[command(subcommand)]
        cmd: Option<BackupCmd>,
        /// Any existing rclone remote, e.g. `hetzner-crypt:Photos` (layout: <remote>/<shoot>/…).
        #[arg(long, conflicts_with = "local", required_unless_present = "local")]
        remote: Option<String>,
        /// "Keep a local copy instead": a folder; copies are re-hashed with BLAKE3.
        #[arg(long)]
        local: Option<PathBuf>,
        /// Also back up photos you rejected, into `rejects/`.
        #[arg(long)]
        rejects: bool,
        /// Also back up the card's videos, into `videos/` (read straight from the card).
        #[arg(long)]
        videos: bool,
        /// Also back up edits, versions, ratings, flags and info, one JSON per photo, into `edits/`.
        #[arg(long)]
        edits: bool,
        /// Also back up the exported files, into `exports/`.
        #[arg(long)]
        exports: bool,
        /// A folder for the exports (default: beside the RAWs).
        #[arg(long, requires = "exports", conflicts_with = "exports_remote")]
        exports_local: Option<PathBuf>,
        /// An rclone remote for the exports.
        #[arg(long, requires = "exports")]
        exports_remote: Option<String>,
        /// Leave the RAWs out; needs --edits or --exports.
        #[arg(long)]
        no_raws: bool,
        /// A library folder's id instead of --shoot; one added without a card backs up its exports only.
        #[arg(long)]
        folder: Option<i64>,
    },
    /// Cloud accounts: list them, sign in to one, or add JPEGs to a Google Photos album.
    Cloud {
        #[command(subcommand)]
        cmd: CloudCmd,
    },
    /// Delete from the card only what is backed up and verified: `--plan`, then `--apply <id>`.
    FreeCard {
        /// List exactly what may be deleted now; prints a plan id.
        #[arg(long, conflicts_with = "apply", required_unless_present = "apply")]
        plan: bool,
        /// Re-check everything in the plan, ask you, then delete exactly those files.
        #[arg(long)]
        apply: Option<String>,
        /// With --plan: include rejects even though they were not backed up.
        #[arg(long)]
        rejects_without_backup: bool,
    },
    /// The card itself: `card restore` rebuilds a formatted card from a backup.
    Card {
        #[command(subcommand)]
        cmd: CardCmd,
    },
    /// Settings. Only `free_card.allow_noninteractive` for now (needs a person at a terminal).
    Config {
        #[command(subcommand)]
        cmd: ConfigCmd,
    },
    /// Optional models (scene detection).
    Models {
        #[command(subcommand)]
        cmd: ModelsCmd,
    },
    /// A card split into trips: plan, import, rename, merge (S13).
    Trips {
        #[command(subcommand)]
        cmd: TripsCmd,
    },
    /// Run the engine for the native app: JSON lines on stdin/stdout until end of input (S14).
    Serve(serve::ServeArgs),
}

#[derive(Subcommand)]
enum BackupCmd {
    /// Every past backup, newest first.
    Runs,
    /// Read a backup's files again and compare hashes (default: every backup).
    Check { run: Option<i64> },
    /// The photos of one backup and whether their copies matched, were missing or changed when last checked.
    Photos { run: i64 },
    /// Copy a backup to a folder on this computer and add it to the library. Prints the plan; `--apply <id>` copies.
    /// Never overwrites a file or an edit.
    Restore {
        #[arg(required_unless_present = "apply")]
        run: Option<i64>,
        #[arg(long, required_unless_present = "apply")]
        to: Option<PathBuf>,
        /// Print the plan and its id (the default).
        #[arg(long, conflicts_with = "apply")]
        plan: bool,
        /// Carry out the plan with this id.
        #[arg(long)]
        apply: Option<String>,
    },
}

#[derive(Subcommand)]
enum CloudCmd {
    /// Every account rclone knows, with the `--remote` a backup takes, and iCloud Drive's folder.
    List,
    /// Sign in: opens the browser and waits up to 5 minutes. iCloud Drive needs none (`backup --local`).
    Connect {
        #[arg(value_parser = ["google-drive", "onedrive", "dropbox", "box", "pcloud", "google-photos"])]
        provider: String,
        /// Your own OAuth client; Google is retiring the one rclone shares. The secret is read from
        /// RAWFLOW_CLIENT_SECRET.
        #[arg(long)]
        client_id: Option<String>,
    },
    /// Add JPEGs to an album of a connected Google Photos account; a new album is made. Not a backup.
    Album {
        /// The account's name from `cloud list`.
        account: String,
        album: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
}

#[derive(Subcommand)]
enum TripsCmd {
    /// Where a trip stands and its next step (default: every trip).
    Status {
        trip: Option<String>,
        /// A library folder's id instead, also one added without a card.
        #[arg(long, conflicts_with = "trip")]
        folder: Option<i64>,
    },
    /// The trips a card holds (read-only).
    Plan { src: PathBuf },
    /// The photos on a card with their days (read-only).
    Photos { src: PathBuf },
    /// Import the chosen trips: `--trip "2026-09-01..2026-09-03=Lisbon"` (repeat; a name used
    /// twice is one trip; an existing trip's name adds to it).
    Import {
        src: PathBuf,
        /// Where new trips go (default: ~/Pictures/rawflow).
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long = "trip", required = true)]
        trips: Vec<String>,
    },
    /// Rename a trip: its folder, index and library folder.
    Rename { old: String, new: String },
    /// Merge trip `from` into `into`: prints the plan; `--apply` moves the files.
    Merge {
        from: String,
        into: String,
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Subcommand)]
enum LookCmd {
    /// `rawflow look set DSC01408 DSC01409 teal-amber --strength 0.7`
    Set {
        /// Photo ids, then the preset id last.
        #[arg(required = true, num_args = 2..)]
        args: Vec<String>,
        /// 0–1.5 (100% = 1.0).
        #[arg(long)]
        strength: Option<f64>,
    },
    /// Pick a look per photo from EXIF + scene, with a reason (`look set` choices are kept).
    Auto {
        /// Photo ids (default: all photos in the shoot).
        ids: Vec<String>,
        /// EXIF rules only, no scene detection.
        #[arg(long)]
        no_clip: bool,
        /// Also replace looks you chose with `look set`.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum CardCmd {
    /// Put a backed-up shoot back on a (formatted) card at its original paths, so the camera
    /// can play it again. Only adds files: never deletes, never overwrites a different file.
    Restore {
        /// Shoot name (its folder on the remote).
        shoot: String,
        /// The mounted card, e.g. "/Volumes/SONY A6100".
        card: PathBuf,
        /// Remote the shoot was backed up to (default: the one recorded in the shoot's index).
        #[arg(long)]
        remote: Option<String>,
    },
}

#[derive(Subcommand)]
enum ConfigCmd {
    Get { key: String },
    Set { key: String, value: String },
}

#[derive(Subcommand)]
enum CullCmd {
    /// `rawflow cull set DSC01408 DSC01409 reject` (flag: keep | reject | clear)
    Set {
        /// Photo ids, then the flag last.
        #[arg(required = true, num_args = 2..)]
        args: Vec<String>,
    },
    /// Suggest rejects: softer than best of burst, likely blurry, eyes closed (flags unchanged).
    Suggest {
        /// Photo ids (default: all photos in the shoot).
        ids: Vec<String>,
        /// Photos measured at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
}

#[derive(Subcommand)]
enum ModelsCmd {
    /// Download the scene-detection model (asks first; --yes for scripts).
    Fetch {
        #[arg(value_parser = ["clip", "subject", "animals"])]
        name: String,
        #[arg(long)]
        yes: bool,
    },
    /// Show whether the model is present.
    Status,
}

#[derive(Subcommand)]
enum PresetsCmd {
    /// Built-in and installed presets.
    List,
    /// Write a preset as a file or QR image, or print its share code.
    #[command(group(clap::ArgGroup::new("target").required(true).args(["file", "code", "qr"])))]
    Export {
        id: String,
        /// Write a preset file (never replaces an existing file).
        #[arg(long)]
        file: Option<PathBuf>,
        /// Print the share code.
        #[arg(long)]
        code: bool,
        /// Write a QR image as a PNG (never replaces an existing file).
        #[arg(long)]
        qr: Option<PathBuf>,
    },
    /// Read a preset file, QR image or `RF…` code; install it only with --yes.
    Import {
        /// A file path, or a share code.
        arg: String,
        #[arg(long)]
        yes: bool,
    },
    /// One preset's full JSON.
    Show { id: String },
    /// Check preset files or folders; exit 1 if any is invalid.
    Validate {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Convert a HaldCLUT PNG into a .cube LUT (for your own looks).
    ImportLut {
        /// HaldCLUT .png/.tif, or a .cube file.
        src: PathBuf,
        out: PathBuf,
        /// Output grid size (entries per axis).
        #[arg(long, default_value_t = 33)]
        size: usize,
        #[arg(long)]
        title: Option<String>,
    },
}

#[derive(Subcommand)]
enum EditCmd {
    /// `rawflow edit set DSC01408 exposure_ev=0.3 contrast=10`
    Set {
        id: String,
        #[arg(required = true)]
        kv: Vec<String>,
    },
    /// Clear all tweaks on a photo.
    Reset { id: String },
    /// Keep the current edit in History under a name.
    Snapshot {
        photo: String,
        /// 1 to 80 characters.
        #[arg(long)]
        label: String,
    },
    /// Paste groups of one photo's edit onto others (one transaction; origin `paste`).
    Paste {
        /// The photo the edit is taken from.
        #[arg(long)]
        from: String,
        /// Comma-separated: preset, light, wb, colour, detail, effects, geometry, optics, normalize, retouch, local.
        #[arg(long)]
        groups: String,
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Correct light, white balance and noise, measured on each photo; the look stays. One undo per photo.
    Auto {
        #[arg(required = true)]
        ids: Vec<String>,
        /// all, fine_tune, light, wb or detail.
        #[arg(long, default_value = "all")]
        scope: String,
        /// Change nothing: list the values set by hand that this Auto would replace.
        #[arg(long)]
        check: bool,
    },
    /// Take one part of the last Auto back: light, wb or noise.
    AutoBack { photo: String, part: String },
    /// Set or add to the quick sliders of one or more photos: `rawflow edit quick --add --temp 5 DSC01408 DSC01409`
    Quick {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Add the numbers to what each photo has.
        #[arg(long)]
        add: bool,
        #[arg(long, allow_negative_numbers = true)]
        exposure_ev: Option<f64>,
        #[arg(long, allow_negative_numbers = true)]
        temp: Option<f64>,
        #[arg(long, allow_negative_numbers = true)]
        contrast: Option<f64>,
        /// Degrees, for one photo.
        #[arg(long, allow_negative_numbers = true)]
        straighten: Option<f64>,
    },
    /// "Which do you prefer?": two versions of the photo that differ in one way; `--pick a` or `b` keeps one.
    Prefer {
        photo: String,
        /// The question, from 0.
        #[arg(long, default_value_t = 0)]
        step: u32,
        #[arg(long, value_parser = ["a", "b"])]
        pick: Option<String>,
    },
    /// Straighten by lines drawn on the photo: `rawflow edit level DSC01408 --line 0.1,0.52,0.9,0.5`
    Level {
        photo: String,
        /// x0,y0,x1,y1 in fractions of the photo as its edit shows it. One line turns the photo until it is level or
        /// upright; two to four also set vertical and horizontal.
        #[arg(long = "line", required = true, value_parser = guide_line, allow_hyphen_values = true)]
        lines: Vec<GuideLine>,
    },
    /// Step back one edit.
    Undo { photo: String },
    /// Step forward one edit.
    Redo { photo: String },
    /// Every kept edit of the photo, newest first.
    History { photo: String },
    /// Move to a History entry, as that many undos or redos would; later entries stay until the next edit.
    Go {
        photo: String,
        #[arg(allow_negative_numbers = true)]
        seq: String,
    },
    /// Name a History entry, so that it is kept: `rawflow edit name DSC01408 12 "Before the crop"`
    Name {
        photo: String,
        #[arg(allow_negative_numbers = true)]
        seq: String,
        /// 1 to 80 characters.
        #[arg(required_unless_present = "clear")]
        name: Option<String>,
        /// Take the name away.
        #[arg(long, conflicts_with = "name")]
        clear: bool,
    },
    /// Make a History entry the current edit again.
    Restore {
        photo: String,
        #[arg(allow_negative_numbers = true)]
        seq: String,
    },
    /// Retouch spots: `rawflow edit retouch DSC01408 add --kind heal --x 0.4 --y 0.3 --r 0.01`
    Retouch {
        photo: String,
        #[command(subcommand)]
        cmd: RetouchCmd,
    },
    /// Masks that change part of the photo: `rawflow edit local DSC01408 add linear`
    Local {
        photo: String,
        #[command(subcommand)]
        cmd: LocalCmd,
    },
}

/// Masks and shapes are named by their place in `list`, from 0.
#[derive(Subcommand)]
enum LocalCmd {
    /// The photo's masks and how much more fits.
    List,
    /// Add a mask where the Masks tool puts it (reads the photo).
    Add {
        shape: LocalArg,
        /// Add the shape to this mask instead.
        #[arg(long)]
        to: Option<usize>,
        /// Cut the shape out of the mask.
        #[arg(long, requires = "to")]
        subtract: bool,
    },
    /// One brush stroke through places `x,y`, fractions of the decoded frame; without --mask it starts a new mask.
    Paint {
        #[arg(long)]
        mask: Option<usize>,
        /// Radius as a fraction of the frame's width, 0.001 to 0.25.
        #[arg(long, default_value_t = 0.03)]
        r: f64,
        /// Share of the radius that is soft edge, 0 to 1.
        #[arg(long, default_value_t = 0.5)]
        soft: f64,
        /// Take away from the mask, whatever its shape.
        #[arg(long)]
        erase: bool,
        #[arg(required = true, allow_hyphen_values = true)]
        places: Vec<String>,
    },
    /// What lies inside a line through three or more places `x,y`, fractions of the decoded frame, kept as given;
    /// without --mask it starts a new mask.
    Lasso {
        #[arg(long)]
        mask: Option<usize>,
        /// Cut it out of the mask, whatever its shape.
        #[arg(long, requires = "mask")]
        subtract: bool,
        #[arg(required = true, allow_hyphen_values = true)]
        places: Vec<String>,
    },
    /// Take back the newest brush stroke of a mask.
    Unpaint { mask: usize },
    /// `set 0 exposure_ev=-1 amount=0.8 invert=true luma=0.2,0.4,1,1 y1=0.4`
    Set {
        mask: usize,
        /// The shape that numbers such as `y1` or `feather` belong to.
        #[arg(long, default_value_t = 0)]
        part: usize,
        #[arg(required = true)]
        kv: Vec<String>,
    },
    /// Every slider of a mask to 0; its area stays.
    Reset { mask: usize },
    /// Copy a mask, with its sliders.
    Duplicate { mask: usize },
    /// Remove a mask, or with --part one of its shapes.
    Remove {
        mask: usize,
        #[arg(long)]
        part: Option<usize>,
    },
    /// Remove every mask.
    Clear,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum LocalArg {
    People,
    Sky,
    Linear,
    Radial,
}

#[derive(Subcommand)]
enum RetouchCmd {
    /// Add a spot. Positions are fractions of the decoded frame (sensor orientation, before lens and crop).
    Add {
        #[arg(long)]
        kind: SpotArg,
        #[arg(long)]
        x: f64,
        #[arg(long)]
        y: f64,
        /// Radius as a fraction of the frame's width, 0.001 to 0.25.
        #[arg(long)]
        r: f64,
        /// Where heal and clone copy from; left out, rawflow picks a place.
        #[arg(long, requires = "sy")]
        sx: Option<f64>,
        #[arg(long, requires = "sx")]
        sy: Option<f64>,
        /// Share of the radius that is soft edge, 0 to 1.
        #[arg(long, default_value_t = 0.5)]
        feather: f64,
    },
    /// Remove one spot by its index in `list`, from 0.
    Remove { index: usize },
    /// Remove every spot.
    Clear,
    /// The photo's spots, in the order they are applied.
    List,
}

/// `x0,y0,x1,y1`; the core checks the values.
fn guide_line(s: &str) -> Result<GuideLine, String> {
    let v = s
        .split(',')
        .map(|n| {
            n.trim()
                .parse()
                .map_err(|_| format!("'{n}' is not a number"))
        })
        .collect::<Result<Vec<f64>, _>>()?;
    match v[..] {
        [x0, y0, x1, y1] => Ok(GuideLine { x0, y0, x1, y1 }),
        _ => Err("use x0,y0,x1,y1".to_string()),
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SpotArg {
    /// Covers a blemish, matched to the colour and light around it.
    Heal,
    /// Copies another place exactly as it is.
    Clone,
    RedEye,
}

#[derive(Subcommand)]
enum PhotoCmd {
    /// The photo's state: edit, rating, flag, look, paths.
    Show { photo: String },
    /// Rating 0 to 5.
    Rate {
        photo: String,
        #[arg(allow_negative_numbers = true)]
        rating: String,
    },
    /// none, pick or reject.
    Flag { photo: String, flag: String },
    /// Print the path of the photo's thumbnail.
    Thumbnail {
        photo: String,
        #[arg(long)]
        edited: bool,
    },
    /// left, changed or exported.
    ExportState { photo: String },
    /// Metadata read from an original on disk.
    Exif { path: PathBuf },
    /// What the Edit view's Details tab shows for an original: the main facts, then every other EXIF field.
    Details { path: PathBuf },
}

#[derive(Subcommand)]
enum InfoCmd {
    /// Print it (empty fields when nothing was written).
    Get { photo: String },
    /// Change it. A field you leave out keeps its value; "" empties it.
    Set {
        photo: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        caption: Option<String>,
        /// Repeat for each keyword; together they replace the old list.
        #[arg(long = "keyword")]
        keywords: Option<Vec<String>>,
        #[arg(long)]
        creator: Option<String>,
        #[arg(long)]
        copyright: Option<String>,
    },
}

#[derive(Subcommand)]
enum VersionsCmd {
    /// The photo's versions and which one is open.
    List { photo: String },
    /// Copy the open edit into a new version and open it.
    Add {
        photo: String,
        /// 1 to 40 characters; left out: "Version N".
        #[arg(long)]
        name: Option<String>,
    },
    /// Open a version: its edit becomes the photo's edit (one undo step).
    Switch { photo: String, slot: u32 },
    Rename {
        photo: String,
        slot: u32,
        name: String,
    },
    /// Copy a version into a new one and open it.
    Duplicate { photo: String, slot: u32 },
    /// Replace the open version's edit with another version's (one undo step).
    CopyFrom { photo: String, slot: u32 },
    /// Delete a version and its undo steps; the last one cannot be deleted.
    Delete { photo: String, slot: u32 },
}

#[derive(Subcommand)]
enum LibraryCmd {
    /// Add a folder of originals.
    Add { dir: PathBuf },
    /// Remove an added folder from the library (files and edits stay).
    Remove {
        #[arg(allow_negative_numbers = true)]
        folder: String,
    },
    /// The added folders.
    Folders,
    /// List a folder's files (hashing comes later: `library hash`).
    Scan {
        #[arg(allow_negative_numbers = true)]
        folder: String,
        /// Also list JPEGs paired with a RAW.
        #[arg(long)]
        paired_jpegs: bool,
    },
    /// Hash files the scan listed.
    Hash {
        /// Most files to hash in this run.
        #[arg(long, default_value = "1000", allow_negative_numbers = true)]
        max: String,
    },
    /// List photos.
    Query(QueryArgs),
    /// The copies rawflow keeps of the library (edits, ratings, history), newest first.
    Backups,
    /// Go back to a copy: prints the plan; `--apply` does it, after a copy of the library as it is now.
    Restore {
        /// A copy's id from `library backups`.
        id: String,
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Args)]
struct QueryArgs {
    #[arg(long, allow_negative_numbers = true)]
    folder: Option<String>,
    /// capture_time, name or rating.
    #[arg(long)]
    sort: Option<String>,
    #[arg(long)]
    desc: bool,
    #[arg(long, allow_negative_numbers = true)]
    min_rating: Option<String>,
    /// Comma list of pick, reject, none.
    #[arg(long)]
    flag: Option<String>,
    /// true or false.
    #[arg(long)]
    edited: Option<String>,
    /// Comma list of left, changed, exported.
    #[arg(long)]
    export: Option<String>,
    /// Comma list of raw, jpeg, png, tiff.
    #[arg(long)]
    kind: Option<String>,
    /// true or false.
    #[arg(long)]
    offline: Option<String>,
    /// Show JPEGs paired with a RAW.
    #[arg(long)]
    paired_jpegs: bool,
}

#[derive(Subcommand)]
enum ExportPresetsCmd {
    /// Every preset, the app's choices and which preset they are equal to.
    List,
    /// Make a preset's choices the app's.
    Use { name: String },
    /// Keep choices under a new name. A taken name is refused.
    Save {
        name: String,
        /// Folder the preset exports to (default: none, the folder stays as chosen).
        #[arg(long)]
        dest: Option<PathBuf>,
        #[command(flatten)]
        choices: ExportChoices,
    },
    /// Remove one of your own.
    Remove { name: String },
}

/// The export choices a preset holds, the folder aside.
#[derive(Args)]
struct ExportChoices {
    /// Start from this export preset and the app's file name; the other flags change it.
    #[arg(long)]
    preset: Option<String>,
    /// jpeg, tiff16 or png16.
    #[arg(long)]
    format: Option<String>,
    /// 1 to 100 (JPEG only).
    #[arg(long, allow_negative_numbers = true)]
    quality: Option<String>,
    /// Longest edge in pixels, 256 to 20000 (v1 name: `--size`).
    #[arg(long, alias = "size", allow_negative_numbers = true)]
    long_edge: Option<String>,
    /// all, no-gps (default: the location is left out) or none.
    #[arg(long)]
    metadata: Option<String>,
}

#[derive(Args)]
struct ExportArgs {
    /// Photos (hash, path or `<shoot>/<id>`); default every photo in the library.
    ids: Vec<String>,
    /// Folder to write to.
    #[arg(long)]
    dest: Option<PathBuf>,
    /// v1 name of `--dest`.
    #[arg(long)]
    out: Option<PathBuf>,
    #[command(flatten)]
    choices: ExportChoices,
    /// File name template: `{name}`, `{seq}`, `{date}`, `{preset}`.
    #[arg(long)]
    name: Option<String>,
    /// Export every photo again, not only the pending ones.
    #[arg(long)]
    all: bool,
    /// Also write a file for each other version of a photo: `<file> <version name>`.
    #[arg(long)]
    every_version: bool,
    /// Photos rendered at once, 1 to 8.
    #[arg(long, allow_negative_numbers = true)]
    jobs: Option<String>,
    /// Print the plan and write nothing.
    #[arg(long)]
    plan: bool,
    /// v1: only photos never exported or changed since export (what pending already means).
    #[arg(long)]
    only_left: bool,
}

/// (exit code, message) for failures.
type Fail = (u8, String);

fn err<E: std::fmt::Display>(code: u8) -> impl Fn(E) -> Fail {
    move |e| (code, e.to_string())
}

/// A failure of a library-backed command: the core's stable code, its text and its data,
/// printed in the envelope as `error`, `code`, `detail` (exit code 1).
struct Coded {
    code: Option<&'static str>,
    msg: String,
    detail: Value,
}

impl From<EditError> for Coded {
    fn from(e: EditError) -> Self {
        Coded {
            code: Some(e.code()),
            msg: e.to_string(),
            detail: e.detail(),
        }
    }
}

impl From<PreviewError> for Coded {
    fn from(e: PreviewError) -> Self {
        Coded {
            code: Some(e.code()),
            msg: e.to_string(),
            detail: match &e {
                PreviewError::Edit(e) => e.detail(),
                _ => json!({}),
            },
        }
    }
}

impl From<ExportError> for Coded {
    fn from(e: ExportError) -> Self {
        match e {
            ExportError::Library(e) => e.into(),
            e => Coded {
                code: Some(e.code()),
                msg: e.to_string(),
                detail: json!({}),
            },
        }
    }
}

impl From<PresetError> for Coded {
    fn from(e: PresetError) -> Self {
        Coded {
            code: Some(e.code()),
            msg: e.to_string(),
            detail: e.detail(),
        }
    }
}

impl From<TripError> for Coded {
    fn from(e: TripError) -> Self {
        Coded {
            code: Some(e.code()),
            msg: e.to_string(),
            detail: e.detail(),
        }
    }
}

impl From<String> for Coded {
    fn from(msg: String) -> Self {
        Coded {
            code: None,
            msg,
            detail: json!({}),
        }
    }
}

type Done = Result<(u8, Value), Coded>;

/// A bad argument value, `E_ARG` as the core words it.
fn arg(name: &str, why: &str) -> Coded {
    EditError::Arg {
        name: name.to_string(),
        why: why.to_string(),
    }
    .into()
}

/// A number given as text; anything unparsable or too large for `T` is `E_ARG`.
fn num<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, Coded> {
    v.trim()
        .parse()
        .map_err(|_| arg(name, "not a whole number in range"))
}

fn truth(name: &str, v: &str) -> Result<bool, Coded> {
    match v {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(arg(name, "use true or false")),
    }
}

/// A comma list, each word through `one`.
fn words<T>(
    name: &str,
    v: &str,
    one: impl Fn(&str) -> Option<T>,
    use_: &str,
) -> Result<Vec<T>, Coded> {
    v.split(',')
        .map(|w| one(w.trim()).ok_or_else(|| arg(name, use_)))
        .collect()
}

/// The envelope body of a library-backed command; the failure keeps the core's code.
fn finish(r: Done) -> Result<(u8, Value), Fail> {
    match r {
        Ok(ok) => Ok(ok),
        Err(c) => {
            let mut body = json!({ "error": c.msg });
            if let Some(code) = c.code {
                body["code"] = json!(code);
                body["detail"] = c.detail;
            }
            Ok((1, body))
        }
    }
}

/// The library, with today's copy of it made (S04 item 35) and migrated (S01 §3.6), as every library-backed command
/// starts. A copy that fails stops no command.
fn open_lib() -> Result<Library, Coded> {
    let lib = Library::open_default()?;
    if let Err(e) = lib.copy_daily() {
        eprintln!("rawflow: {e}");
    }
    lib.migrate_v1(false)?;
    Ok(lib)
}

/// The photo's current document; a newer or unreadable one is the core's error.
fn current_doc(lib: &Library, hash: &str) -> Result<edit::EditDoc, Coded> {
    Ok(workflow::current_doc(lib, hash)?)
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = if e.use_stderr() { 2 } else { 0 };
            if code == 2 && std::env::args().any(|a| a == "--json") {
                let msg = e.kind().to_string();
                println!(
                    "{}",
                    json!({ "schema": 1, "command": null, "ok": false, "error": msg })
                );
            }
            let _ = e.print();
            return ExitCode::from(code);
        }
    };
    // Serve owns stdout for its protocol; nothing else may print there.
    if let Cmd::Serve(args) = &cli.cmd {
        return serve::main(args);
    }
    let name = command_name(&cli.cmd);
    let (code, body) = match run(&cli) {
        Ok((code, v)) => (code, v),
        Err((code, msg)) => (code, json!({ "error": msg })),
    };
    let mut body = body;
    if code == 3 && body.get("error").is_none() {
        body["error"] = json!("partial failure: see failed / conflicts");
    }
    if cli.json {
        let mut out = json!({ "schema": 1, "command": name, "ok": code == 0 });
        out.as_object_mut()
            .unwrap()
            .extend(body.as_object().cloned().unwrap_or_default());
        println!("{out}");
    } else if let Some(e) = body.get("error") {
        eprintln!("rawflow {name}: {}", e.as_str().unwrap_or_default());
    } else {
        println!("{}", human(&body));
    }
    ExitCode::from(code)
}

fn command_name(c: &Cmd) -> &'static str {
    match c {
        Cmd::Import { .. } => "import",
        Cmd::Status => "status",
        Cmd::Edit {
            cmd: EditCmd::Set { .. },
        } => "edit set",
        Cmd::Edit {
            cmd: EditCmd::Reset { .. },
        } => "edit reset",
        Cmd::Edit {
            cmd: EditCmd::Snapshot { .. },
        } => "edit snapshot",
        Cmd::Edit {
            cmd: EditCmd::Paste { .. },
        } => "edit paste",
        Cmd::Edit {
            cmd: EditCmd::Auto { .. },
        } => "edit auto",
        Cmd::Edit {
            cmd: EditCmd::AutoBack { .. },
        } => "edit auto-back",
        Cmd::Edit {
            cmd: EditCmd::Quick { .. },
        } => "edit quick",
        Cmd::Edit {
            cmd: EditCmd::Prefer { .. },
        } => "edit prefer",
        Cmd::Edit {
            cmd: EditCmd::Level { .. },
        } => "edit level",
        Cmd::Edit {
            cmd: EditCmd::Undo { .. },
        } => "edit undo",
        Cmd::Edit {
            cmd: EditCmd::Redo { .. },
        } => "edit redo",
        Cmd::Edit {
            cmd: EditCmd::History { .. },
        } => "edit history",
        Cmd::Edit {
            cmd: EditCmd::Go { .. },
        } => "edit go",
        Cmd::Edit {
            cmd: EditCmd::Name { .. },
        } => "edit name",
        Cmd::Edit {
            cmd: EditCmd::Restore { .. },
        } => "edit restore",
        Cmd::Edit {
            cmd: EditCmd::Retouch { .. },
        } => "edit retouch",
        Cmd::Edit {
            cmd: EditCmd::Local { .. },
        } => "edit local",
        Cmd::Photo { cmd } => match cmd {
            PhotoCmd::Show { .. } => "photo show",
            PhotoCmd::Rate { .. } => "photo rate",
            PhotoCmd::Flag { .. } => "photo flag",
            PhotoCmd::Thumbnail { .. } => "photo thumbnail",
            PhotoCmd::ExportState { .. } => "photo export-state",
            PhotoCmd::Exif { .. } => "photo exif",
            PhotoCmd::Details { .. } => "photo details",
        },
        Cmd::Info {
            cmd: InfoCmd::Get { .. },
        } => "info get",
        Cmd::Info {
            cmd: InfoCmd::Set { .. },
        } => "info set",
        Cmd::Versions { cmd } => match cmd {
            VersionsCmd::List { .. } => "versions list",
            VersionsCmd::Add { .. } => "versions add",
            VersionsCmd::Switch { .. } => "versions switch",
            VersionsCmd::Rename { .. } => "versions rename",
            VersionsCmd::Duplicate { .. } => "versions duplicate",
            VersionsCmd::CopyFrom { .. } => "versions copy-from",
            VersionsCmd::Delete { .. } => "versions delete",
        },
        Cmd::Library { cmd } => match cmd {
            LibraryCmd::Add { .. } => "library add",
            LibraryCmd::Remove { .. } => "library remove",
            LibraryCmd::Folders => "library folders",
            LibraryCmd::Scan { .. } => "library scan",
            LibraryCmd::Hash { .. } => "library hash",
            LibraryCmd::Query(_) => "library query",
            LibraryCmd::Backups => "library backups",
            LibraryCmd::Restore { apply: false, .. } => "library restore plan",
            LibraryCmd::Restore { apply: true, .. } => "library restore apply",
        },
        Cmd::Render { .. } => "render",
        Cmd::Export(_) => "export",
        Cmd::ExportPresets { cmd } => match cmd {
            ExportPresetsCmd::List => "export-presets list",
            ExportPresetsCmd::Use { .. } => "export-presets use",
            ExportPresetsCmd::Save { .. } => "export-presets save",
            ExportPresetsCmd::Remove { .. } => "export-presets remove",
        },
        Cmd::ExportSample { .. } => "export-sample",
        Cmd::Look {
            cmd: LookCmd::Set { .. },
        } => "look set",
        Cmd::Look {
            cmd: LookCmd::Auto { .. },
        } => "look auto",
        Cmd::Models {
            cmd: ModelsCmd::Fetch { .. },
        } => "models fetch",
        Cmd::Models {
            cmd: ModelsCmd::Status,
        } => "models status",
        Cmd::Review { .. } => "review",
        Cmd::Backup { cmd, .. } => match cmd {
            None => "backup",
            Some(BackupCmd::Runs) => "backup runs",
            Some(BackupCmd::Check { .. }) => "backup check",
            Some(BackupCmd::Photos { .. }) => "backup photos",
            Some(BackupCmd::Restore { apply: None, .. }) => "backup restore plan",
            Some(BackupCmd::Restore { .. }) => "backup restore apply",
        },
        Cmd::Cloud { cmd } => match cmd {
            CloudCmd::List => "cloud list",
            CloudCmd::Connect { .. } => "cloud connect",
            CloudCmd::Album { .. } => "cloud album",
        },
        Cmd::Card { .. } => "card restore",
        Cmd::FreeCard { plan: true, .. } => "free-card plan",
        Cmd::FreeCard { .. } => "free-card apply",
        Cmd::Config {
            cmd: ConfigCmd::Get { .. },
        } => "config get",
        Cmd::Config {
            cmd: ConfigCmd::Set { .. },
        } => "config set",
        Cmd::Cull {
            cmd: CullCmd::Set { .. },
        } => "cull set",
        Cmd::Cull {
            cmd: CullCmd::Suggest { .. },
        } => "cull suggest",
        Cmd::Presets {
            cmd: PresetsCmd::List,
        } => "presets list",
        Cmd::Presets {
            cmd: PresetsCmd::Export { .. },
        } => "presets export",
        Cmd::Presets {
            cmd: PresetsCmd::Import { .. },
        } => "presets import",
        Cmd::Presets {
            cmd: PresetsCmd::Show { .. },
        } => "presets show",
        Cmd::Presets {
            cmd: PresetsCmd::Validate { .. },
        } => "presets validate",
        Cmd::Presets {
            cmd: PresetsCmd::ImportLut { .. },
        } => "presets import-lut",
        Cmd::Serve(_) => "serve",
        Cmd::Trips { cmd } => match cmd {
            TripsCmd::Status { .. } => "trips status",
            TripsCmd::Plan { .. } => "trips plan",
            TripsCmd::Photos { .. } => "trips photos",
            TripsCmd::Import { .. } => "trips import",
            TripsCmd::Rename { .. } => "trips rename",
            TripsCmd::Merge { apply: false, .. } => "trips merge plan",
            TripsCmd::Merge { apply: true, .. } => "trips merge apply",
        },
    }
}

/// ponytail: human output is the JSON body, pretty-printed; nicer text when the app needs it.
fn human(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn run(cli: &Cli) -> Result<(u8, Value), Fail> {
    match &cli.cmd {
        Cmd::Import { src } => {
            if !src.is_dir() {
                return Err((2, format!("not a folder: {}", src.display())));
            }
            let name = cli
                .shoot
                .clone()
                .unwrap_or_else(|| shoot::default_name(src));
            let t = Instant::now();
            let r = shoot::import(src, &name).map_err(err(1))?;
            let code = if r.conflicts.is_empty() { 0 } else { 3 };
            let mut v = serde_json::to_value(&r).unwrap();
            v["seconds"] = json!(round2(t.elapsed().as_secs_f64()));
            Ok((code, v))
        }
        Cmd::Status => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let c = ix.counts().map_err(err(1))?;
            let mut v = json!({ "shoot": name, "counts": c });
            if cli.json {
                let photos: Vec<Value> = ix
                    .all()
                    .map_err(err(1))?
                    .into_iter()
                    .map(|p| {
                        let state = match &p.exported_hash {
                            None => "left",
                            Some(h) if *h == p.edit_hash => "exported",
                            Some(_) => "changed",
                        };
                        json!({ "id": p.id, "state": state, "preset": p.preset, "reason": p.reason, "look_source": p.look_source, "cull": p.cull,
                                "suggestion": p.suggestion.as_deref().and_then(|s| serde_json::from_str::<Value>(s).ok()),
                                "edit": serde_json::from_str::<Value>(&p.edit_json).unwrap_or(Value::Null),
                                "export_path": p.export_path })
                    })
                    .collect();
                v["photos"] = json!(photos);
            }
            Ok((0, v))
        }
        Cmd::Edit { cmd } => finish(edit_cmd(cli, cmd).map(|v| (0, v))),
        Cmd::Photo { cmd } => finish(photo_cmd(cli, cmd).map(|v| (0, v))),
        Cmd::Info { cmd } => finish(info_cmd(cli, cmd).map(|v| (0, v))),
        Cmd::Versions { cmd } => finish(versions_cmd(cli, cmd).map(|v| (0, v))),
        Cmd::Library { cmd } => finish(library_cmd(cmd).map(|v| (0, v))),
        Cmd::Render {
            id,
            out,
            size,
            preset,
        } => finish(render_cmd(cli, id, out, *size, preset.as_deref()).map(|v| (0, v))),
        Cmd::Export(a) => finish(export_cmd(cli, a)),
        Cmd::Look {
            cmd:
                LookCmd::Auto {
                    ids,
                    no_clip,
                    force,
                },
        } => finish(look_auto(cli, ids, *no_clip, *force)),
        Cmd::Models { cmd } => models(cli, cmd),
        Cmd::Backup { cmd: Some(cmd), .. } => finish(backup_cmd(cmd)),
        Cmd::Backup {
            cmd: None,
            remote,
            local,
            rejects,
            videos,
            edits,
            exports,
            exports_local,
            exports_remote,
            no_raws,
            folder,
        } => {
            // with a folder, a --shoot given too is the core's to refuse
            let shoots = match folder {
                Some(_) => cli.shoot.iter().cloned().collect(),
                None => vec![shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?.0],
            };
            let t = Instant::now();
            let dest = |remote: &Option<String>, local: &Option<PathBuf>| match (remote, local) {
                (Some(rm), _) => Ok(Some(Dest::Remote(rm.clone()))),
                (_, Some(dir)) => std::path::absolute(dir).map(|d| Some(Dest::Local(d))),
                _ => Ok(None),
            };
            let req = trips::BackupRequest {
                shoots: shoots.clone(),
                folder: *folder,
                dest: dest(remote, local)
                    .map_err(err(2))?
                    .ok_or((2, "pass --local or --remote".to_string()))?,
                exports_dest: dest(exports_remote, exports_local).map_err(err(2))?,
                parts: BackupParts {
                    raws: !no_raws,
                    edits: *edits,
                    exports: *exports,
                },
                opts: rawflow_core::backup::Opts {
                    rejects: *rejects,
                    videos: *videos,
                },
            };
            let done = || -> Done {
                let r = trips::backup_trips(&open_lib()?, &req, &|_| {}, &AtomicBool::new(false))?;
                let mut v = json!(r);
                v["shoot"] = json!(shoots.first());
                v["seconds"] = json!(round2(t.elapsed().as_secs_f64()));
                Ok((if r.failed.is_empty() { 0 } else { 3 }, v))
            };
            finish(done())
        }
        Cmd::FreeCard {
            plan,
            apply,
            rejects_without_backup,
        } => free_card(cli, *plan, apply.as_deref(), *rejects_without_backup),
        Cmd::Cloud { cmd } => finish(cloud_cmd(cmd)),
        Cmd::Config { cmd } => config_cmd(cmd),
        Cmd::ExportPresets { cmd } => finish(export_presets_cmd(cmd)),
        Cmd::ExportSample {
            photo,
            choices,
            all,
        } => finish(export_sample_cmd(cli, photo, choices, all)),
        Cmd::Trips { cmd } => finish(trips_cmd(cmd)),
        Cmd::Serve(_) => Err((2, "serve runs from main".to_string())),
        Cmd::Card {
            cmd:
                CardCmd::Restore {
                    shoot,
                    card,
                    remote,
                },
        } => {
            let remote = match remote {
                Some(r) => r.clone(),
                None => {
                    // The index may be gone (new Mac); then --remote is required.
                    let keys = shoot::open_shoot(Some(shoot))
                        .ok()
                        .and_then(|(_, ix)| ix.meta_keys("layout:").ok())
                        .unwrap_or_default();
                    match keys.as_slice() {
                        [one] => one.trim_start_matches("layout:").to_string(),
                        [] => {
                            return Err((
                                2,
                                format!("no layout backup recorded for {shoot}: pass --remote"),
                            ))
                        }
                        _ => {
                            return Err((
                                2,
                                format!(
                                    "{shoot} was backed up to several remotes ({}): pass --remote",
                                    keys.join(", ")
                                ),
                            ))
                        }
                    }
                }
            };
            let r = rawflow_core::card::restore(&remote, shoot, card).map_err(err(1))?;
            let ok = r.conflicts.is_empty() && r.missing.is_empty() && r.wrong_size.is_empty();
            if !cli.json && ok {
                eprintln!("{}", r.hint);
            }
            Ok((if ok { 0 } else { 3 }, serde_json::to_value(&r).unwrap()))
        }
        Cmd::Cull {
            cmd: CullCmd::Suggest { ids, jobs },
        } => cull_suggest(cli, ids, (*jobs).max(1)),
        Cmd::Cull {
            cmd: CullCmd::Set { args },
        } => finish(cull_set(cli, args).map(|v| (0, v))),
        Cmd::Review {
            out,
            size,
            jobs,
            cull,
        } => review(cli, out, *size, (*jobs).max(1), *cull),
        Cmd::Look {
            cmd: LookCmd::Set { args, strength },
        } => finish(look_set(cli, args, *strength).map(|v| (0, v))),
        Cmd::Presets { cmd } => match cmd {
            PresetsCmd::List => finish(presets_list()),
            PresetsCmd::Export { id, file, code, qr } => {
                finish(presets_export(id, file.as_deref(), *code, qr.as_deref()))
            }
            PresetsCmd::Import { arg, yes } => finish(presets_import(arg, *yes)),
            PresetsCmd::Show { id } => {
                let l = presets::find(id).map_err(err(2))?;
                Ok((0, json!({ "preset": l.preset })))
            }
            PresetsCmd::Validate { paths } => {
                let r = presets::validate(paths);
                let bad = r.values().filter(|e| !e.is_empty()).count();
                let code = if bad == 0 && !r.is_empty() { 0 } else { 1 };
                let mut v = json!({ "checked": r.len(), "invalid": bad, "files": r });
                if code != 0 {
                    v["error"] = json!(if r.is_empty() {
                        "no preset files found".to_string()
                    } else {
                        format!("{bad} invalid preset(s)")
                    });
                }
                Ok((code, v))
            }
            PresetsCmd::ImportLut {
                src,
                out,
                size,
                title,
            } => {
                if !(2..=rawflow_core::lut::MAX_SIZE).contains(size) {
                    return Err((
                        2,
                        format!("--size {size} outside 2..={}", rawflow_core::lut::MAX_SIZE),
                    ));
                }
                let is_cube = src
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("cube"));
                // ponytail: the 5 MB cap guards what we load at render time; a big source
                // file is fine here because the output is resampled to `size`.
                let full = if is_cube {
                    Lut::parse(&std::fs::read_to_string(src).map_err(err(2))?).map_err(err(2))?
                } else {
                    Lut::from_hald(&image::open(src).map_err(err(2))?.into_rgb8())
                        .map_err(err(2))?
                };
                let mut lut = full.resample(*size);
                if let Some(t) = title {
                    lut = lut.with_title(t);
                }
                std::fs::write(out, lut.to_cube()).map_err(err(1))?;
                Ok((
                    0,
                    json!({ "out": out, "from_size": full.size, "size": lut.size }),
                ))
            }
        },
    }
}

/// `presets list`: one row per built-in and installed preset, `id` without its `@version`.
fn presets_list() -> Done {
    let lib = open_lib()?;
    let rows: Vec<Value> = preset::list(&lib)
        .into_iter()
        .map(|e| {
            let id = match e.state {
                PresetState::Ok => e.id.split('@').next().unwrap_or(&e.id).to_string(),
                _ => e.id,
            };
            json!({ "id": id, "name": e.name, "version": e.version, "category": e.category,
                    "builtin": e.builtin, "has_lut": e.has_lut })
        })
        .collect();
    Ok((0, json!({ "presets": rows })))
}

/// `presets export <id>`: the share code, or a file or QR image that is never overwritten.
fn presets_export(id: &str, file: Option<&Path>, code: bool, qr: Option<&Path>) -> Done {
    if code {
        let look = presets::find(id).map_err(|_| PresetError::Unknown { id: id.to_string() })?;
        return Ok((0, json!({ "share_code": share::to_code(&look.preset)? })));
    }
    let lib = open_lib()?;
    let (path, kind) = match (file, qr) {
        (Some(p), _) => (p, ExportKind::File),
        (None, Some(p)) => (p, ExportKind::QrPng { px: 768 }),
        (None, None) => return Err("give --file, --code or --qr".to_string().into()),
    };
    share::export_path(&lib, id, path, kind, false)?;
    Ok((0, json!({ "id": id, "out": path })))
}

/// `presets import <path or code>`: the credit view; installs only with `--yes`.
fn presets_import(arg: &str, yes: bool) -> Done {
    let imported = if Path::new(arg).exists() {
        share::import_path(arg)?
    } else if arg.starts_with("RF") {
        share::Imported {
            preset: share::from_code(arg)?,
            lut: None,
        }
    } else {
        return Err(PresetError::Io {
            cause: "No such file.".to_string(),
            why: None,
        }
        .into());
    };
    let mut body = json!({ "credit": share::credit(&imported.preset), "installed": false });
    if yes {
        let lib = open_lib()?;
        body["installed"] = json!(preset::install(&lib, imported.preset, imported.lut)?);
    }
    Ok((0, body))
}

fn models(cli: &Cli, cmd: &ModelsCmd) -> Result<(u8, Value), Fail> {
    use rawflow_core::models;
    match cmd {
        ModelsCmd::Status => {
            let rows: Vec<Value> = models::all()
                .iter()
                .map(|m| {
                    json!({ "name": m.id, "purpose": m.purpose, "model": m.version, "file": m.path,
                            "bytes": m.bytes, "license": m.license, "present": m.present() })
                })
                .collect();
            Ok((0, json!({ "models": rows })))
        }
        ModelsCmd::Fetch { name, yes } => {
            use std::io::{IsTerminal, Write};
            let m = models::find(name).map_err(err(2))?;
            let mb = |n: u64| n / 1_000_000;
            // A build that cannot run models says so before it asks.
            if m.state() != models::ModelState::Unavailable && !m.present() && !yes {
                if cli.json || !std::io::stdin().is_terminal() {
                    return Err((
                        2,
                        format!("downloading {} MB needs consent: pass --yes", mb(m.bytes)),
                    ));
                }
                eprint!(
                    "Download the {} model ({} {} MB, {}) to {}? [y/N] ",
                    m.id,
                    m.purpose,
                    mb(m.bytes),
                    m.license,
                    m.path.display()
                );
                let mut a = String::new();
                std::io::stdin().read_line(&mut a).map_err(err(1))?;
                if !a.trim().eq_ignore_ascii_case("y") {
                    return Err((2, "not downloaded".into()));
                }
            }
            let show = !cli.json && std::io::stderr().is_terminal();
            let last = std::sync::atomic::AtomicU64::new(u64::MAX);
            let progress = |p: rawflow_core::library::Progress| {
                let n = mb(p.done);
                if show && last.swap(n, std::sync::atomic::Ordering::Relaxed) != n {
                    eprint!("\r{n} of {} MB", mb(p.total));
                    let _ = std::io::stderr().flush();
                }
            };
            let r = models::fetch(&m, &progress, &AtomicBool::new(false));
            if show && last.into_inner() != u64::MAX {
                eprintln!();
            }
            r.map_err(err(1))?;
            Ok((
                0,
                json!({ "name": m.id, "path": m.path, "verified": true, "model": m.version }),
            ))
        }
    }
}

/// Facts + scene scores → rules → look + reason, for each photo not chosen by hand. Reads and
/// writes the library only (`<photo>` as everywhere); the preset set is loaded once for the run.
fn look_auto(cli: &Cli, ids: &[String], no_clip: bool, force: bool) -> Done {
    use rawflow_core::auto::{apply, tally, Catalog, Models};
    let lib = open_lib()?;
    let catalog = Catalog::load();
    let rules = catalog.rules()?;
    let photos: Vec<(String, String)> = if ids.is_empty() {
        // v1: every photo of the shoot (`--shoot`, else the most recent one).
        lib.shoot_photos(cli.shoot.as_deref())?
            .into_iter()
            .map(|h| (h.clone(), h))
            .collect()
    } else {
        ids.iter()
            .map(|id| Ok((id.clone(), lib.resolve_photo(id, cli.shoot.as_deref())?)))
            .collect::<Result<_, Coded>>()?
    };
    let mut models = Models::load(no_clip)?;
    let clip_on = models.scene_on();
    let t = Instant::now();
    let (mut out, mut failed, mut skipped) = (Vec::new(), Vec::new(), 0u32);
    for (id, hash) in &photos {
        match apply(&lib, hash, &catalog, &rules, &mut models, force) {
            Ok(Some(d)) => {
                if !cli.json {
                    eprintln!("{}  {}", id, d.reason);
                }
                out.push((id, d));
            }
            Ok(None) => skipped += 1,
            Err(e) => failed.push(json!({ "id": id, "error": e })),
        }
    }
    let decided: Vec<_> = out.iter().map(|(_, d)| d.clone()).collect();
    let (by_preset, by_scene) = tally(&decided);
    let out: Vec<Value> = out
        .iter()
        .map(|(id, d)| {
            let mut v = json!(d);
            v["id"] = json!(id);
            v
        })
        .collect();
    let code = if failed.is_empty() { 0 } else { 3 };
    Ok((
        code,
        json!({
            "shoot": cli.shoot, "scene_detection": clip_on, "decided": out.len(), "skipped_manual": skipped, "failed": failed,
            "by_preset": by_preset, "by_scene": by_scene, "seconds": round2(t.elapsed().as_secs_f64()),
            "photos": if cli.json { json!(out) } else { Value::Null },
            "note": if clip_on { Value::Null } else { json!("scene detection off: run `rawflow models fetch clip` for scene-aware looks") },
            "counts": lib.export_counts()?,
        }),
    ))
}

/// Per-photo grain seed from its content hash, so re-exports are byte-identical.
fn seed(blake3_hex: &str) -> u64 {
    u64::from_str_radix(blake3_hex.get(..16).unwrap_or("0"), 16).unwrap_or(0)
}

/// The v2 document of a v1 one (S01 §3.6 migration, the one `edit::EditDoc::parse` has).
fn v2(e: &EditDoc) -> Result<rawflow_core::edit::EditDoc, String> {
    match rawflow_core::edit::EditDoc::parse(&e.to_json()).map_err(|e| e.to_string())? {
        rawflow_core::edit::Loaded::Current(d) => Ok(d),
        rawflow_core::edit::Loaded::Newer { .. } => Err("edit is from a newer rawflow".into()),
    }
}

/// The choices as settings: of the preset, else S08's defaults, with the flags on top.
fn export_choices(lib: &Library, a: &ExportChoices) -> Result<ExportSettings, Coded> {
    let mut s = match &a.preset {
        Some(name) => export::preset_settings(lib, name)?,
        None => ExportSettings::default(),
    };
    if let Some(f) = &a.format {
        s.format = match f.as_str() {
            "jpeg" => ExportFormat::Jpeg,
            "tiff16" => ExportFormat::Tiff16,
            "png16" => ExportFormat::Png16,
            _ => return Err(setting("format", "use jpeg, tiff16 or png16")),
        };
    }
    if let Some(q) = &a.quality {
        s.quality = num("quality", q)?;
    }
    if let Some(n) = &a.long_edge {
        s.resize = Resize::LongEdge(num("long-edge", n)?);
    }
    if let Some(m) = &a.metadata {
        s.metadata = match m.as_str() {
            "all" => MetadataMode::All,
            "no-gps" => MetadataMode::NoGps,
            "none" => MetadataMode::None,
            _ => return Err(setting("metadata", "use all, no-gps or none")),
        };
    }
    Ok(s)
}

fn export_presets_cmd(cmd: &ExportPresetsCmd) -> Done {
    let lib = open_lib()?;
    match cmd {
        ExportPresetsCmd::List => {}
        ExportPresetsCmd::Use { name } => {
            export::preset_use(&lib, name)?;
        }
        ExportPresetsCmd::Save {
            name,
            dest,
            choices,
        } => {
            let mut s = export_choices(&lib, choices)?;
            s.dest = match dest {
                Some(d) => std::path::absolute(d).map_err(|e| arg("dest", &e.to_string()))?,
                None => PathBuf::new(), // also the app's folder, which came with `--preset`
            };
            export::preset_save(&lib, name, &s)?;
        }
        ExportPresetsCmd::Remove { name } => export::preset_remove(&lib, name)?,
    }
    Ok((0, json!(export::export_presets(&lib)?)))
}

fn export_sample_cmd(cli: &Cli, photo: &str, choices: &ExportChoices, all: &[String]) -> Done {
    let lib = open_lib()?;
    let shoot_arg = cli.shoot.as_deref();
    let s = export_choices(&lib, choices)?;
    let key = ItemKey::Hash(lib.resolve_photo(photo, shoot_arg)?);
    let all = export_keys(&lib, shoot_arg, all)?;
    let cache = export::SampleCache::default();
    let r = export::sample(&lib, &cache, &key, &all, &s)?;
    Ok((if r.picture.is_some() { 0 } else { 3 }, json!(r)))
}

/// The photos named, else every one of the shoot that is not a reject (v1 skipped rejects too).
fn export_keys(lib: &Library, shoot: Option<&str>, ids: &[String]) -> Result<Vec<ItemKey>, Coded> {
    if ids.is_empty() {
        return Ok(lib.default_selection(shoot)?);
    }
    ids.iter()
        .map(|id| Ok(ItemKey::Hash(lib.resolve_photo(id, shoot)?)))
        .collect()
}

/// `rawflow export` (S08 §3.5): the flags become an `ExportSettings`, then `export::plan` and,
/// without `--plan`, `export::run`. Nothing else happens here.
fn export_cmd(cli: &Cli, a: &ExportArgs) -> Done {
    let lib = open_lib()?;
    let shoot_arg = cli.shoot.as_deref();
    if a.dest.is_some() && a.out.is_some() && a.dest != a.out {
        return Err(arg(
            "dest",
            "--dest and --out (its v1 name) name different folders",
        ));
    }
    let mut s = export_choices(&lib, &a.choices)?;
    let dest = match a.dest.clone().or_else(|| a.out.clone()) {
        Some(d) => d,
        None if !s.dest.as_os_str().is_empty() => s.dest.clone(),
        // v1 compatibility: a shoot invocation with no folder keeps v1's default folder.
        None => match shoot_arg {
            Some(s) => shoot::default_export_dir(s),
            None => {
                return Err(ExportError::Dest {
                    dest: "(no --dest given)".into(),
                }
                .into())
            }
        },
    };
    // v1 made the folder: a run does, a plan only says it will.
    let will_create = export::prepare_dest(&dest, !a.plan)?;
    s.dest = dest;
    if let Some(n) = &a.name {
        s.name = n.clone();
    }
    if a.all {
        s.scope = Scope::All;
    }
    s.every_version |= a.every_version;
    if let Some(j) = &a.jobs {
        s.jobs = num("jobs", j)?;
    }
    let keys = export_keys(&lib, shoot_arg, &a.ids)?;
    if a.plan {
        let plan = export::plan_preview(&lib, &keys, &s)?;
        return Ok((
            0,
            json!({ "dest": plan.settings.dest, "will_create": will_create, "plan": plan }),
        ));
    }
    let plan = export::plan(&lib, &keys, &s)?;
    let t = Instant::now();
    let progress = |p: rawflow_core::library::Progress| {
        if !cli.json {
            eprintln!("[{}/{}]", p.done, p.total);
        }
    };
    let report = export::run(&lib, &plan, &progress, &AtomicBool::new(false))?;
    let code = if report.failed.is_empty() && report.stopped.is_none() {
        0
    } else {
        3
    };
    Ok((
        code,
        json!({
            "dest": plan.settings.dest, "planned": plan.items.len(), "skipped": plan.skipped,
            "report": report, "seconds": round2(t.elapsed().as_secs_f64()),
            "counts": lib.export_counts()?,
        }),
    ))
}

fn setting(name: &str, why: &str) -> Coded {
    ExportError::Setting {
        name: name.to_string(),
        why: why.to_string(),
    }
    .into()
}

/// `edit set|reset|snapshot|undo|redo|history|go|name|restore`: the photo goes through the core
/// resolver, then one library call.
fn edit_cmd(cli: &Cli, cmd: &EditCmd) -> Result<Value, Coded> {
    let lib = open_lib()?;
    let shoot_arg = cli.shoot.as_deref();
    match cmd {
        EditCmd::Set { id, kv } => {
            let mut pairs = Vec::new();
            for pair in kv {
                pairs.push(
                    pair.split_once('=')
                        .ok_or_else(|| arg("kv", &format!("expected key=value, got {pair}")))?,
                );
            }
            let hash = lib.resolve_photo(id, shoot_arg)?;
            let mut doc = current_doc(&lib, &hash)?;
            for (k, v) in pairs {
                doc.set(k, v)?;
            }
            let changed = lib.commit(&hash, &doc, Origin::Edit, None)?;
            Ok(json!({
                "hash": hash, "changed": changed,
                "edit": serde_json::from_str::<Value>(&doc.to_canonical_json()).unwrap_or(Value::Null),
                "counts": lib.export_counts()?,
            }))
        }
        EditCmd::Reset { id } => {
            let hash = lib.resolve_photo(id, shoot_arg)?;
            let changed = lib.reset(&hash)?;
            Ok(json!({ "hash": hash, "changed": changed }))
        }
        EditCmd::Snapshot { photo, label } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            lib.snapshot(&hash, label)?;
            Ok(json!({ "hash": hash, "label": label }))
        }
        EditCmd::Paste { from, groups, ids } => {
            // Every group and photo first, so a typo changes nothing.
            let groups = groups
                .split(',')
                .map(edit::Group::parse)
                .collect::<Result<Vec<_>, _>>()?;
            let from = lib.resolve_photo(from, shoot_arg)?;
            let source = current_doc(&lib, &from)?;
            let targets = ids
                .iter()
                .map(|id| Ok(ItemKey::Hash(lib.resolve_photo(id, shoot_arg)?)))
                .collect::<Result<Vec<_>, Coded>>()?;
            let report = workflow::paste_batch(
                &lib,
                &source,
                Some(&from),
                &groups,
                &targets,
                &|_| {},
                &AtomicBool::new(false),
            )?;
            Ok(json!(report))
        }
        EditCmd::Auto { ids, scope, check } => {
            let scope = auto::AutoScope::parse(scope)?;
            let hashes = ids
                .iter()
                .map(|id| Ok(lib.resolve_photo(id, shoot_arg)?))
                .collect::<Result<Vec<_>, Coded>>()?;
            let engine = Engine::new(false);
            if *check {
                return Ok(json!(auto::auto_replaces(&lib, &engine, &hashes, scope)?));
            }
            if let [hash] = hashes.as_slice() {
                let done = auto::fix(&lib, &engine, hash, scope)?;
                return Ok(json!({
                    "hash": hash, "changed": done.wrote, "parts": done.parts, "edit": done.doc,
                    "counts": lib.export_counts()?,
                }));
            }
            let targets: Vec<_> = hashes.into_iter().map(ItemKey::Hash).collect();
            let progress = |p: rawflow_core::library::Progress| {
                if !cli.json {
                    eprintln!("[{}/{}]", p.done, p.total);
                }
            };
            Ok(json!(workflow::auto_fix_batch(
                &lib,
                scope,
                &targets,
                &progress,
                &AtomicBool::new(false),
            )?))
        }
        EditCmd::AutoBack { photo, part } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            let (doc, changed) = auto::take_back(&lib, &hash, auto::AutoPartId::parse(part)?)?;
            Ok(json!({ "hash": hash, "changed": changed, "edit": doc }))
        }
        EditCmd::Quick {
            ids,
            add,
            exposure_ev,
            temp,
            contrast,
            straighten,
        } => {
            let targets = ids
                .iter()
                .map(|id| Ok(ItemKey::Hash(lib.resolve_photo(id, shoot_arg)?)))
                .collect::<Result<Vec<_>, Coded>>()?;
            let q = edit::QuickEdit {
                add: *add,
                exposure_ev: *exposure_ev,
                temp: *temp,
                contrast: *contrast,
                straighten: *straighten,
            };
            Ok(json!(workflow::quick_batch(&lib, &q, &targets, &[])?))
        }
        EditCmd::Prefer { photo, step, pick } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            let pair = edit::prefer_pair(&current_doc(&lib, &hash)?, *step)?;
            let (Some(side), Some(p)) = (pick, &pair) else {
                return Ok(json!({ "hash": hash, "changed": false, "pair": pair }));
            };
            let doc = if side == "a" { &p.a.doc } else { &p.b.doc };
            let changed = lib.commit(&hash, doc, Origin::Edit, None)?;
            Ok(json!({ "hash": hash, "changed": changed, "pair": pair }))
        }
        EditCmd::Level { photo, lines } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            let doc = current_doc(&lib, &hash)?;
            let file = on_disk(&lib, &hash)?;
            let l = Engine::new(false).level_lines_path(&file, &doc, lines)?;
            let changed = lib.commit(&hash, &l.doc, Origin::Edit, None)?;
            Ok(json!({
                "hash": hash, "changed": changed, "edit": l.doc, "lines": l.lines,
                "residual_deg": l.residual_deg, "refused": l.refused,
            }))
        }
        EditCmd::Undo { photo } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            Ok(json!({ "hash": hash, "changed": lib.undo(&hash)? }))
        }
        EditCmd::Redo { photo } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            Ok(json!({ "hash": hash, "changed": lib.redo(&hash)? }))
        }
        EditCmd::History { photo } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            Ok(json!({
                "hash": hash, "rows": lib.history_rows(&hash)?, "history": lib.history(&hash)?,
            }))
        }
        EditCmd::Go { photo, seq } => {
            let n: u64 = num("seq", seq)?;
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            Ok(json!({ "hash": hash, "seq": n, "changed": lib.go_to_step(&hash, n)? }))
        }
        EditCmd::Name {
            photo, seq, name, ..
        } => {
            let n: u64 = num("seq", seq)?;
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            lib.name_step(&hash, n, name.as_deref())?;
            Ok(json!({ "hash": hash, "seq": n, "name": name }))
        }
        EditCmd::Restore { photo, seq } => {
            let n: u64 = num("seq", seq)?;
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            Ok(json!({ "hash": hash, "seq": n, "changed": lib.restore(&hash, n)? }))
        }
        EditCmd::Retouch { photo, cmd } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            let mut doc = current_doc(&lib, &hash)?;
            match cmd {
                RetouchCmd::List => {
                    return Ok(json!({ "hash": hash, "spots": doc.spots() }));
                }
                RetouchCmd::Add {
                    kind,
                    x,
                    y,
                    r,
                    sx,
                    sy,
                    feather,
                } => {
                    let kind = match kind {
                        SpotArg::Heal => SpotKind::Heal,
                        SpotArg::Clone => SpotKind::Clone,
                        SpotArg::RedEye => SpotKind::RedEye,
                    };
                    let (mut sx, mut sy) = (*sx, *sy);
                    if kind != SpotKind::RedEye && sx.is_none() {
                        // Refused with the spot's own index, before the photo is read (`x`, `y` stand in for the source).
                        doc.clone().add_spot(Spot {
                            kind,
                            x: *x,
                            y: *y,
                            r: *r,
                            feather: *feather,
                            sx: Some(*x),
                            sy: Some(*y),
                        })?;
                        let file = on_disk(&lib, &hash)?;
                        let s = Engine::new(false).retouch_source_path(&file, &doc, *x, *y, *r)?;
                        (sx, sy) = (Some(s.sx), Some(s.sy));
                    }
                    doc.add_spot(Spot {
                        kind,
                        x: *x,
                        y: *y,
                        r: *r,
                        feather: *feather,
                        sx,
                        sy,
                    })?;
                }
                RetouchCmd::Remove { index } => {
                    doc.remove_spot(*index)?;
                }
                RetouchCmd::Clear => doc = edit::reset_group(&doc, edit::Group::Retouch),
            }
            let changed = lib.commit(&hash, &doc, Origin::Edit, None)?;
            Ok(json!({
                "hash": hash, "changed": changed, "spots": doc.spots(),
                "counts": lib.export_counts()?,
            }))
        }
        EditCmd::Local { photo, cmd } => {
            let hash = lib.resolve_photo(photo, shoot_arg)?;
            let done = local_cmd(&lib, &hash, &current_doc(&lib, &hash)?, cmd)?;
            if matches!(cmd, LocalCmd::List) {
                return Ok(json!({ "hash": hash, "masks": done.doc.masks(), "room": done.room }));
            }
            let changed = lib.commit(&hash, &done.doc, Origin::Edit, None)?;
            Ok(json!({
                "hash": hash, "changed": changed, "masks": done.doc.masks(), "mask": done.mask,
                "part": done.part, "room": done.room, "counts": lib.export_counts()?,
            }))
        }
    }
}

/// One `edit local` command as core edits of `doc`.
fn local_cmd(
    lib: &Library,
    hash: &str,
    doc: &edit::EditDoc,
    cmd: &LocalCmd,
) -> Result<LocalEdit, Coded> {
    let op = match cmd {
        LocalCmd::List => LocalOp::Read { mask: None },
        LocalCmd::Add {
            shape,
            to,
            subtract,
        } => {
            // A mask that is not there, before the photo is read.
            edit::local_edit(doc, LocalOp::Read { mask: *to })?;
            let kind = match shape {
                LocalArg::People => LocalKind::People,
                LocalArg::Sky => LocalKind::Sky,
                LocalArg::Linear => LocalKind::Linear,
                LocalArg::Radial => LocalKind::Radial,
            };
            let mut new = Engine::new(false).local_new_path(&on_disk(lib, hash)?, doc, kind)?;
            match (to, new.parts.pop()) {
                (Some(mask), Some(mut new)) => {
                    if *subtract {
                        new.op = PartOp::Subtract;
                    }
                    LocalOp::AddPart { mask: *mask, new }
                }
                (_, part) => {
                    new.parts.extend(part);
                    LocalOp::AddMask { new }
                }
            }
        }
        LocalCmd::Paint {
            mask,
            r,
            soft,
            erase,
            places,
        } => LocalOp::AddStroke {
            mask: *mask,
            r: *r,
            soft: *soft,
            erase: *erase,
            pts: places
                .iter()
                .map(|p| numbers("places", p))
                .collect::<Result<_, _>>()?,
            // The typed places are as few as they need to be, so the frame's true shape does not matter.
            aspect: 1.0,
        },
        LocalCmd::Lasso {
            mask,
            subtract,
            places,
        } => LocalOp::AddLoop {
            mask: *mask,
            cut: *subtract,
            pts: places
                .iter()
                .map(|p| numbers("places", p))
                .collect::<Result<_, _>>()?,
            aspect: 1.0,
        },
        LocalCmd::Unpaint { mask } => LocalOp::UndoStroke { mask: *mask },
        LocalCmd::Set { mask, part, kv } => {
            let mask = *mask;
            let mut done = edit::local_edit(doc, LocalOp::Read { mask: Some(mask) })?;
            for pair in kv {
                let (key, v) = pair
                    .split_once('=')
                    .ok_or_else(|| arg(pair, "write it as key=value"))?;
                let now = done.doc.masks().get(mask);
                let shape = now
                    .and_then(|m| m.parts.get(*part))
                    .map(|p| p.shape.clone());
                let mut range = now.map(|m| m.range.clone()).unwrap_or_default();
                let op = match key {
                    "amount" => LocalOp::SetAmount {
                        mask,
                        amount: dec(key, v)?,
                    },
                    "invert" => LocalOp::SetInvert {
                        mask,
                        invert: truth(key, v)?,
                    },
                    "off" => LocalOp::SetOff {
                        mask,
                        off: truth(key, v)?,
                    },
                    "luma" | "colour" => {
                        let on = v != "none";
                        if key == "luma" {
                            range.luma = on.then(|| numbers(key, v)).transpose()?;
                        } else {
                            range.colour = on
                                .then(|| numbers(key, v))
                                .transpose()?
                                .map(|[hue, width, soft]| HueRange { hue, width, soft });
                        }
                        LocalOp::SetRange { mask, range }
                    }
                    "x" | "y" | "x0" | "y0" | "x1" | "y1" | "rx" | "ry" | "angle" | "feather" => {
                        let mut shape =
                            shape.ok_or_else(|| arg("part", &format!("no part {part}")))?;
                        shape.set(key, dec(key, v)?)?;
                        LocalOp::SetShape {
                            mask,
                            part: *part,
                            shape,
                        }
                    }
                    _ => LocalOp::SetSlider {
                        mask,
                        slider: key.to_string(),
                        value: dec(key, v)?,
                    },
                };
                done = edit::local_edit(&done.doc, op)?;
            }
            return Ok(done);
        }
        LocalCmd::Reset { mask } => LocalOp::ResetSliders { mask: *mask },
        LocalCmd::Duplicate { mask } => LocalOp::DuplicateMask { mask: *mask },
        LocalCmd::Remove { mask, part: None } => LocalOp::RemoveMask { mask: *mask },
        LocalCmd::Remove {
            mask,
            part: Some(part),
        } => LocalOp::RemovePart {
            mask: *mask,
            part: *part,
        },
        LocalCmd::Clear => LocalOp::Clear,
    };
    Ok(edit::local_edit(doc, op)?)
}

/// `N` numbers with commas between them.
fn numbers<const N: usize>(name: &str, text: &str) -> Result<[f64; N], Coded> {
    let all = text
        .split(',')
        .map(|v| dec(name, v))
        .collect::<Result<Vec<_>, _>>()?;
    all.try_into()
        .map_err(|_| arg(name, &format!("needs {N} numbers with commas between them")))
}

fn dec(name: &str, v: &str) -> Result<f64, Coded> {
    v.trim().parse().map_err(|_| arg(name, "not a number"))
}

/// The first of the photo's originals that is on disk; `E_FILE_UNREADABLE` when none is.
fn on_disk(lib: &Library, hash: &str) -> Result<PathBuf, Coded> {
    let st = lib.state(hash)?;
    match st.original() {
        Some(p) => Ok(p.clone()),
        None => Err(EditError::FileUnreadable {
            path: st
                .paths
                .first()
                .map_or_else(|| hash.to_string(), |p| p.to_string_lossy().into_owned()),
            cause: "the original is not on disk".to_string(),
        }
        .into()),
    }
}

/// `cull set <photo>… keep|reject|clear`: the flag goes to the library, never the v1 index.
fn cull_set(cli: &Cli, args: &[String]) -> Result<Value, Coded> {
    let (word, ids) = args
        .split_last()
        .ok_or_else(|| arg("flag", "name the photos, then keep, reject or clear"))?;
    let flag = match word.as_str() {
        "keep" => Flag::Pick,
        "reject" => Flag::Reject,
        "clear" => Flag::None,
        _ => return Err(arg("flag", "use keep, reject or clear")),
    };
    let lib = open_lib()?;
    // Every id first, so a typo changes nothing.
    let hashes = ids
        .iter()
        .map(|id| lib.resolve_photo(id, cli.shoot.as_deref()))
        .collect::<Result<Vec<_>, _>>()?;
    lib.set_flags(&hashes, flag)?;
    Ok(json!({ "shoot": cli.shoot, "ids": ids, "hashes": hashes, "cull": word }))
}

/// `look set <photo>… <preset> [--strength s]`: the library, `origin = preset`.
fn look_set(cli: &Cli, args: &[String], strength: Option<f64>) -> Result<Value, Coded> {
    let (preset, ids) = args
        .split_last()
        .ok_or_else(|| arg("preset", "name the photos, then the preset"))?;
    let lib = open_lib()?;
    let hashes = ids
        .iter()
        .map(|id| lib.resolve_photo(id, cli.shoot.as_deref()))
        .collect::<Result<Vec<_>, _>>()?;
    let key = rawflow_core::auto::set_looks(
        &lib,
        &rawflow_core::auto::Catalog::load(),
        &hashes,
        preset,
        strength,
    )?;
    Ok(json!({
        "shoot": cli.shoot, "preset": key, "ids": ids, "hashes": hashes, "strength": strength,
        "counts": lib.export_counts()?,
    }))
}

/// `render <photo> --out f`: the photo's document from the library (so a migrated shoot shows
/// its current edits), drawn with its own preset or `--preset`.
fn render_cmd(
    cli: &Cli,
    id: &str,
    out: &std::path::Path,
    size: Option<u32>,
    preset: Option<&str>,
) -> Result<Value, Coded> {
    let lib = open_lib()?;
    let hash = lib.resolve_photo(id, cli.shoot.as_deref())?;
    let doc = current_doc(&lib, &hash)?;
    let file = on_disk(&lib, &hash)?;
    let look = match (preset, &doc.preset) {
        (Some(x), _) => presets::find(x)?,
        (None, Some(p)) => presets::find(p)?,
        (None, None) => presets::find(&edit::implicit().preset.unwrap_or_default())?,
    };
    let t = Instant::now();
    let info =
        render::render(&file, &look, &doc, out, size, seed(&hash)).map_err(|e| e.to_string())?;
    Ok(
        json!({ "id": id, "hash": hash, "out": out, "info": info, "seconds": round2(t.elapsed().as_secs_f64()) }),
    )
}

/// `photo …`: the photo goes through the core resolver, then one library call (`exif` needs none).
fn photo_cmd(cli: &Cli, cmd: &PhotoCmd) -> Result<Value, Coded> {
    if let PhotoCmd::Exif { path } = cmd {
        return Ok(json!({ "path": path, "meta": rawflow_core::exif::read(path)? }));
    }
    if let PhotoCmd::Details { path } = cmd {
        return Ok(json!({ "path": path, "details": rawflow_core::details::details(path, None)? }));
    }
    let lib = open_lib()?;
    let resolve = |p: &str| lib.resolve_photo(p, cli.shoot.as_deref());
    match cmd {
        PhotoCmd::Show { photo } => {
            let hash = resolve(photo)?;
            Ok(json!({ "hash": hash, "state": lib.state(&hash)? }))
        }
        PhotoCmd::Rate { photo, rating } => {
            let n: u8 = num("rating", rating)?;
            let hash = resolve(photo)?;
            lib.set_rating(&hash, n)?;
            Ok(json!({ "hash": hash, "rating": n }))
        }
        PhotoCmd::Flag { photo, flag } => {
            let f = match flag.as_str() {
                "none" => Flag::None,
                "pick" => Flag::Pick,
                "reject" => Flag::Reject,
                _ => return Err(arg("flag", "use none, pick or reject")),
            };
            let hash = resolve(photo)?;
            lib.set_flag(&hash, f)?;
            Ok(json!({ "hash": hash, "flag": f }))
        }
        PhotoCmd::Thumbnail { photo, edited } => {
            let hash = resolve(photo)?;
            let kind = if *edited {
                ThumbKind::Edited
            } else {
                ThumbKind::Base
            };
            let path = lib.thumbnail(&ItemKey::Hash(hash.clone()), kind)?;
            Ok(json!({ "hash": hash, "path": path }))
        }
        PhotoCmd::ExportState { photo } => {
            let hash = resolve(photo)?;
            Ok(json!({ "hash": hash, "export_state": lib.export_state(&hash)? }))
        }
        PhotoCmd::Exif { .. } | PhotoCmd::Details { .. } => Ok(Value::Null),
    }
}

/// `info get|set`: `set` starts from the stored record, so only the named fields change.
fn info_cmd(cli: &Cli, cmd: &InfoCmd) -> Result<Value, Coded> {
    let lib = open_lib()?;
    let (InfoCmd::Get { photo } | InfoCmd::Set { photo, .. }) = cmd;
    let hash = lib.resolve_photo(photo, cli.shoot.as_deref())?;
    if let InfoCmd::Set {
        photo: _,
        title,
        caption,
        keywords,
        creator,
        copyright,
    } = cmd
    {
        let old = lib.info_get(&hash)?;
        let new = PhotoInfo {
            title: title.clone().unwrap_or(old.title),
            caption: caption.clone().unwrap_or(old.caption),
            keywords: keywords.clone().unwrap_or(old.keywords),
            creator: creator.clone().unwrap_or(old.creator),
            copyright: copyright.clone().unwrap_or(old.copyright),
        };
        lib.info_set(&hash, &new)?;
    }
    Ok(json!({ "hash": hash, "info": lib.info_get(&hash)? }))
}

/// `versions …`: one library call, then the list as it is now. `changed` = the photo's edit went through history.
fn versions_cmd(cli: &Cli, cmd: &VersionsCmd) -> Result<Value, Coded> {
    use VersionsCmd::*;
    let lib = open_lib()?;
    let (List { photo }
    | Add { photo, .. }
    | Switch { photo, .. }
    | Rename { photo, .. }
    | Duplicate { photo, .. }
    | CopyFrom { photo, .. }
    | Delete { photo, .. }) = cmd;
    let hash = lib.resolve_photo(photo, cli.shoot.as_deref())?;
    let changed = match cmd {
        List { .. } => false,
        Add { name, .. } => lib.version_add(&hash, name.as_deref()).map(|()| true)?,
        Switch { slot, .. } => lib.version_switch(&hash, *slot)?,
        Rename { slot, name, .. } => lib.version_rename(&hash, *slot, name).map(|()| false)?,
        Duplicate { slot, .. } => lib.version_duplicate(&hash, *slot).map(|()| true)?,
        CopyFrom { slot, .. } => lib.version_copy_from(&hash, *slot)?,
        Delete { slot, .. } => lib.version_delete(&hash, *slot)?,
    };
    let v = lib.versions(&hash)?;
    Ok(json!({ "hash": hash, "changed": changed, "open": v.open, "versions": v.versions }))
}

/// `library add|folders|scan|hash|query`: one library call each.
fn library_cmd(cmd: &LibraryCmd) -> Result<Value, Coded> {
    let lib = open_lib;
    // The copies are files: a library that does not open can still be restored.
    let dir = shoot::data_dir().join("library");
    let no_cancel = AtomicBool::new(false);
    match cmd {
        LibraryCmd::Add { dir } => Ok(json!({ "folder": lib()?.add_folder(dir)? })),
        LibraryCmd::Remove { folder } => {
            let id: i64 = num("folder", folder)?;
            lib()?.remove_folder(id)?;
            Ok(json!({ "folder": id }))
        }
        LibraryCmd::Folders => Ok(json!({ "folders": lib()?.folders()? })),
        LibraryCmd::Scan {
            folder,
            paired_jpegs,
        } => {
            let id: i64 = num("folder", folder)?;
            // ponytail: the stored `show_paired_jpegs` setting has no core home yet; absent = false.
            let report = lib()?.scan(id, *paired_jpegs, &|_| {}, &no_cancel)?;
            Ok(json!({ "folder": id, "report": report }))
        }
        LibraryCmd::Hash { max } => {
            let n: usize = num("max", max)?;
            let report = lib()?.hash_pending(n, &[], &|_, _| {}, &|_| {}, &no_cancel)?;
            Ok(json!({ "report": report }))
        }
        LibraryCmd::Query(a) => {
            let mut q = Query {
                folder: a.folder.as_deref().map(|f| num("folder", f)).transpose()?,
                descending: a.desc,
                show_paired_jpegs: a.paired_jpegs,
                ..Default::default()
            };
            if let Some(s) = &a.sort {
                q.sort = match s.as_str() {
                    "capture_time" => Sort::CaptureTime,
                    "name" => Sort::Name,
                    "rating" => Sort::Rating,
                    _ => return Err(arg("sort", "use capture_time, name or rating")),
                };
            }
            if let Some(n) = &a.min_rating {
                q.filter.min_rating = num("min-rating", n)?;
            }
            if let Some(v) = &a.flag {
                let one = |w: &str| match w {
                    "none" => Some(Flag::None),
                    "pick" => Some(Flag::Pick),
                    "reject" => Some(Flag::Reject),
                    _ => None,
                };
                q.filter.flags = Some(words("flag", v, one, "use pick, reject or none")?);
            }
            if let Some(v) = &a.edited {
                q.filter.edited = Some(truth("edited", v)?);
            }
            if let Some(v) = &a.export {
                let one = |w: &str| match w {
                    "left" => Some(ExportState::Left),
                    "changed" => Some(ExportState::Changed),
                    "exported" => Some(ExportState::Exported),
                    _ => None,
                };
                q.filter.export = Some(words("export", v, one, "use left, changed or exported")?);
            }
            if let Some(v) = &a.kind {
                let one = |w: &str| match w {
                    "raw" => Some(FileKind::Raw),
                    "jpeg" => Some(FileKind::Jpeg),
                    "png" => Some(FileKind::Png),
                    "tiff" => Some(FileKind::Tiff),
                    _ => None,
                };
                q.filter.kinds = Some(words("kind", v, one, "use raw, jpeg, png or tiff")?);
            }
            if let Some(v) = &a.offline {
                q.filter.offline = Some(truth("offline", v)?);
            }
            Ok(json!({ "items": lib()?.query(&q)? }))
        }
        LibraryCmd::Backups => Ok(json!({
            "folder": dir.join("backups"), "copies": rawflow_core::library::copies(&dir)?
        })),
        LibraryCmd::Restore { id, apply: false } => {
            let mut v = json!(rawflow_core::library::copy_plan(&dir, id)?);
            v["next"] = json!(format!("rawflow library restore {id} --apply"));
            Ok(v)
        }
        LibraryCmd::Restore { id, apply: true } => {
            Ok(json!(rawflow_core::library::restore_copy(&dir, id)?))
        }
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Render every photo's current look at `size` and write a self-contained review page.
/// The page and images stay on this machine (they are the owner's photos).
fn review(
    cli: &Cli,
    out: &std::path::Path,
    size: u32,
    jobs: usize,
    cull: bool,
) -> Result<(u8, Value), Fail> {
    let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
    let photos = ix.all().map_err(err(1))?;
    let stem = out
        .file_stem()
        .ok_or((2, "--out needs a file name".to_string()))?
        .to_string_lossy()
        .into_owned();
    let dir_name = format!("{stem}_files");
    let dir = out.with_file_name(&dir_name);
    std::fs::create_dir_all(&dir).map_err(err(1))?;
    let looks = presets::load_all();
    let t = Instant::now();
    let queue = std::sync::Mutex::new(photos.iter());
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            let (queue, looks, dir, failed) = (&queue, &looks, &dir, &failed);
            s.spawn(move || loop {
                let Some(p) = queue.lock().unwrap().next() else {
                    break;
                };
                let pid = p.preset.split('@').next().unwrap_or_default();
                // Before: the camera's embedded preview (unedited, upright).
                let rb =
                    rawflow_core::auto::read_facts(p.cache_path.as_ref()).and_then(|(_, pv)| {
                        pv.ok_or("no embedded preview".to_string())?
                            .to_rgb8()
                            .save(dir.join(format!("{}_before.jpg", p.id)))
                            .map_err(|e| e.to_string())
                    });
                if let Err(e) = rb {
                    failed
                        .lock()
                        .unwrap()
                        .push(json!({ "id": p.id, "error": e }));
                }
                let r = EditDoc::from_json(&p.edit_json).and_then(|e| {
                    let look = looks.get(pid).ok_or(format!("preset {pid} not found"))?;
                    let e = v2(&e)?;
                    render::render(
                        p.cache_path.as_ref(),
                        look,
                        &e,
                        &dir.join(format!("{}.jpg", p.id)),
                        Some(size),
                        seed(&p.blake3),
                    )
                    .map_err(|e| e.to_string())
                });
                if let Err(e) = r {
                    failed
                        .lock()
                        .unwrap()
                        .push(json!({ "id": p.id, "error": e }));
                }
            });
        }
    });
    let mut cards = String::new();
    for p in photos.iter().filter(|_| cull) {
        let s: Value = p
            .suggestion
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null);
        let group = match (s["burst"].as_u64(), s["burst_size"].as_u64()) {
            (Some(b), Some(n)) if n > 1 => format!("similar frames #{b} ({n} frames)"),
            _ => "single frame".into(),
        };
        cards += &format!(
            "<figure data-id=\"{id}\" data-before=\"{dir}/{id}_before.jpg\" data-after=\"{dir}/{id}.jpg\"><img loading=\"lazy\" src=\"{dir}/{id}_before.jpg\" alt=\"{id}\"><figcaption><b>{id}</b> · <span>{group}</span></figcaption>\
             <div class=\"v\"><button class=\"ok on\" aria-pressed=\"true\">✓ Keep</button><button class=\"no\" aria-pressed=\"false\">✗ Reject</button></div></figure>\n",
            id = html_escape(&p.id),
            dir = html_escape(&dir_name),
            group = html_escape(&group),
        );
    }
    for p in photos.iter().filter(|_| !cull) {
        let preset = p.preset.split('@').next().unwrap_or_default();
        cards += &format!(
            "<figure data-id=\"{id}\" data-before=\"{dir}/{id}_before.jpg\" data-after=\"{dir}/{id}.jpg\"><img loading=\"lazy\" src=\"{dir}/{id}.jpg\" alt=\"{id}\"><figcaption><b>{id}</b> · {preset}<br><span>{reason}</span></figcaption>\
             <div class=\"v\"><button class=\"ok on\" aria-pressed=\"true\">✓ Good as is</button><button class=\"no\" aria-pressed=\"false\">✗ Needs a fix</button></div></figure>\n",
            id = html_escape(&p.id),
            dir = html_escape(&dir_name),
            preset = html_escape(preset),
            reason = html_escape(p.reason.as_deref().unwrap_or("(no reason: run look auto)")),
        );
    }
    let (title, hint) = if cull {
        (
            format!("{name}-cull"),
            "Mark ✗ on every frame you'd delete. Pick why with the pills: shot problems (delete) and edit problems (for tuning). Click a photo or Gallery view for a large view with a before/after slider.",
        )
    } else {
        (
            name.clone(),
            "Mark ✗ on any photo you would want to fix by hand.",
        )
    };
    let html = include_str!("review.html")
        .replace("{{HINT}}", hint)
        .replace("{{SHOOT}}", &html_escape(&title))
        .replace("{{CARDS}}", &cards);
    std::fs::write(out, html).map_err(err(1))?;
    let failed = failed.into_inner().unwrap();
    let code = if failed.is_empty() { 0 } else { 3 };
    Ok((
        code,
        json!({ "shoot": name, "out": out, "images": dir, "photos": photos.len(), "failed": failed,
                      "seconds": round2(t.elapsed().as_secs_f64()) }),
    ))
}

/// Measure every photo (half-size raw + preview detectors), group bursts, store suggestions.
fn cull_suggest(cli: &Cli, ids: &[String], jobs: usize) -> Result<(u8, Value), Fail> {
    use rawflow_core::cull;
    let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
    let start = Instant::now();
    let r = cull::suggest(
        &ix,
        ids,
        jobs,
        &|_| {},
        &std::sync::atomic::AtomicBool::new(false),
    )
    .map_err(|e| match e {
        cull::Error::NoPhoto(id) => (2, format!("no photo {id} in shoot {name}")),
        e => (1, e.to_string()),
    })?;
    let code = if r.failed.is_empty() { 0 } else { 3 };
    let mut v = json!({
        "shoot": name, "measured": r.measured, "skipped": r.skipped, "failed": r.failed, "tags": r.tags,
        "bursts": r.bursts,
        "animals_model": r.animals_model, "tuning": r.tuning, "seconds": round2(start.elapsed().as_secs_f64()),
    });
    if cli.json {
        v["photos"] = json!(r
            .photos
            .iter()
            .map(|p| json!({ "id": p.id, "suggestion": p.suggestion }))
            .collect::<Vec<_>>());
    }
    Ok((code, v))
}

const NONINTERACTIVE_KEY: &str = "free_card.allow_noninteractive";

fn config_path() -> PathBuf {
    shoot::data_dir().join("config.json")
}

fn config() -> Value {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

fn save_config(v: &Value) -> Result<(), Fail> {
    std::fs::create_dir_all(shoot::data_dir()).map_err(err(1))?;
    std::fs::write(config_path(), serde_json::to_string_pretty(v).unwrap()).map_err(err(1))
}

/// Ask on the terminal; true only for an exact typed answer. Never true without a TTY.
fn confirm_typed(prompt: &str, want: &str) -> bool {
    use std::io::{IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        return false;
    }
    eprint!("{prompt} Type {want} to continue: ");
    let _ = std::io::stderr().flush();
    let mut a = String::new();
    std::io::stdin().read_line(&mut a).is_ok() && a.trim() == want
}

fn config_cmd(cmd: &ConfigCmd) -> Result<(u8, Value), Fail> {
    match cmd {
        ConfigCmd::Get { key } => Ok((0, json!({ "key": key, "value": config()[key] }))),
        ConfigCmd::Set { key, value } => {
            if key != NONINTERACTIVE_KEY {
                return Err((2, format!("unknown setting {key}")));
            }
            let on = match value.as_str() {
                "true" => true,
                "false" => false,
                _ => return Err((2, "value must be true or false".into())),
            };
            // §3c #4: only a person may let scripts free the card. Turning it off is always fine.
            if on
                && !confirm_typed(
                    "This lets scripts and agents delete verified files from your card without asking you.",
                    "allow",
                )
            {
                return Ok((4, json!({ "error": "needs a person at a terminal to type 'allow'", "key": key })));
            }
            let mut c = config();
            c[key.as_str()] = json!(on);
            save_config(&c)?;
            Ok((0, json!({ "key": key, "value": on })))
        }
    }
}

/// `<start>..<end>=<name>` → a trip selection (dates are checked by the core).
fn trip_sel(v: &str) -> Result<TripSel, Coded> {
    let bad = || {
        arg(
            "trip",
            "use <start>..<end>=<name>, e.g. 2026-09-01..2026-09-03=Lisbon",
        )
    };
    let (range, name) = v.split_once('=').ok_or_else(bad)?;
    let (start, end) = range.split_once("..").ok_or_else(bad)?;
    Ok(TripSel {
        name: name.to_string(),
        start: start.trim().to_string(),
        end: end.trim().to_string(),
    })
}

/// `backup runs|check|restore`: the core's reports as they are.
fn cloud_cmd(cmd: &CloudCmd) -> Done {
    use rawflow_core::cloud;
    let v1 = |e: rawflow_core::backup::Error| Coded::from(e.to_string());
    let never = AtomicBool::new(false);
    match cmd {
        CloudCmd::List => Ok((0, json!(cloud::places()))),
        CloudCmd::Connect {
            provider,
            client_id,
        } => {
            let p = serde_json::from_value(json!(provider.replace('-', "_")))
                .map_err(|e| arg("provider", &e.to_string()))?;
            let secret = std::env::var("RAWFLOW_CLIENT_SECRET").ok();
            if client_id.is_some() && secret.is_none() {
                return Err(arg("client_id", "set RAWFLOW_CLIENT_SECRET too"));
            }
            let client = client_id.as_deref().zip(secret.as_deref());
            Ok((0, json!(cloud::connect(p, client, &never).map_err(v1)?)))
        }
        CloudCmd::Album {
            account,
            album,
            files,
        } => {
            let r = cloud::upload_album(account, album, files, &|_| {}, &never).map_err(v1)?;
            Ok((if r.failed.is_empty() { 0 } else { 3 }, json!(r)))
        }
    }
}

fn backup_cmd(cmd: &BackupCmd) -> Done {
    use rawflow_core::backup::{self, RunState};
    let v1 = |e: backup::Error| Coded::from(e.to_string());
    let lib = open_lib()?;
    let never = AtomicBool::new(false);
    match cmd {
        BackupCmd::Runs => Ok((0, json!({ "runs": backup::runs(&lib).map_err(v1)? }))),
        BackupCmd::Check { run } => {
            let ids: Vec<i64> = run.iter().copied().collect();
            let runs = backup::check(&lib, &ids, &|_| {}, &never).map_err(v1)?;
            let good = runs.iter().all(|r| r.state == RunState::Verified);
            Ok((if good { 0 } else { 3 }, json!({ "runs": runs })))
        }
        BackupCmd::Photos { run } => Ok((
            0,
            json!({ "photos": backup::photos(&lib, *run).map_err(v1)? }),
        )),
        BackupCmd::Restore {
            apply: Some(id), ..
        } => {
            let r = backup::restore_apply(&lib, id, &|_| {}, &never).map_err(v1)?;
            Ok((if r.failed.is_empty() { 0 } else { 3 }, json!(r)))
        }
        BackupCmd::Restore { run, to, .. } => {
            let (Some(run), Some(to)) = (run, to) else {
                return Err(arg("to", "pass a backup's id and --to <folder>"));
            };
            let to = std::path::absolute(to).map_err(|e| arg("to", &e.to_string()))?;
            let p = backup::restore_plan(&lib, *run, &to).map_err(v1)?;
            let mut v = json!(p);
            v["next"] = json!(format!("rawflow backup restore --apply {}", p.id));
            Ok((0, v))
        }
    }
}

fn trips_cmd(cmd: &TripsCmd) -> Done {
    match cmd {
        TripsCmd::Status {
            trip: None,
            folder: None,
        } => Ok((0, json!({ "trips": trips::list_status(&open_lib()?)? }))),
        TripsCmd::Status { trip, folder } => {
            let s = trips::status(&open_lib()?, trip.as_deref(), *folder)?;
            Ok((0, json!(s)))
        }
        TripsCmd::Plan { src } => Ok((0, json!(trips::plan(src)?))),
        TripsCmd::Photos { src } => Ok((0, json!({ "photos": trips::card_photos(src)? }))),
        TripsCmd::Import {
            src,
            root,
            trips: t,
        } => {
            let sels = t
                .iter()
                .map(|v| trip_sel(v))
                .collect::<Result<Vec<_>, _>>()?;
            // a relative `--root` is relative to the working directory (core takes absolute paths)
            let root = std::path::absolute(root.clone().unwrap_or_else(trips::default_root))
                .map_err(|e| arg("root", &e.to_string()))?;
            let r = trips::import(src, &root, &sels, &|_| {}, &AtomicBool::new(false))?;
            let conflicts = r.trips.iter().any(|t| !t.report.conflicts.is_empty());
            Ok((if conflicts { 3 } else { 0 }, json!(r)))
        }
        TripsCmd::Rename { old, new } => Ok((0, json!(trips::rename(&open_lib()?, old, new)?))),
        TripsCmd::Merge { from, into, apply } => {
            if *apply {
                Ok((0, json!(trips::merge_apply(&open_lib()?, from, into)?)))
            } else {
                Ok((0, json!(trips::merge_plan(from, into)?)))
            }
        }
    }
}

fn gb(b: u64) -> String {
    format!("{:.2} GB", b as f64 / 1e9)
}

fn free_card(
    cli: &Cli,
    plan: bool,
    apply: Option<&str>,
    rejects_without_backup: bool,
) -> Result<(u8, Value), Fail> {
    use rawflow_core::freecard;
    if plan {
        let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
        let p = freecard::plan(&ix, &name, rejects_without_backup).map_err(err(1))?;
        let freed = trips::freed(std::slice::from_ref(&name), &p).map_err(err(1))?;
        let remotes: std::collections::BTreeSet<&str> = p
            .files
            .iter()
            .flat_map(|f| f.copies.iter().map(|c| c.remote.as_str()))
            .collect();
        return Ok((
            0,
            json!({ "shoot": name, "plan_id": p.id, "files": p.files.len(), "bytes": p.bytes, "size": gb(p.bytes),
                    "remotes": remotes, "skipped": p.skipped, "freed": freed, "plan_file": freecard::plans_dir().join(format!("{}.json", p.id)),
                    "next": format!("rawflow free-card --apply {}", p.id) }),
        ));
    }
    let id = apply.unwrap();
    let p = freecard::load(id).map_err(err(2))?;
    let (_, ix) = shoot::open_shoot(Some(&p.shoot)).map_err(err(2))?;
    let problems = freecard::precheck(&ix, &p).map_err(err(1))?;
    if !problems.is_empty() {
        return Ok((
            4,
            json!({ "plan_id": id, "error": "something changed since the plan; nothing was deleted", "problems": problems }),
        ));
    }
    // §3c #5: warn once per remote when the cloud would be the only copy.
    let mut c = config();
    let mut warnings = Vec::new();
    for r in freecard::only_copy(&p) {
        let seen = c["warned_only_copy"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == r.as_str()));
        if !seen {
            warnings.push(format!(
                "{r} will be the only copy of these photos. Consider also keeping a local copy (rawflow backup --local <folder>)."
            ));
            if !c["warned_only_copy"].is_array() {
                c["warned_only_copy"] = json!([]);
            }
            c["warned_only_copy"].as_array_mut().unwrap().push(json!(r));
        }
    }
    for w in &warnings {
        eprintln!("Note: {w}");
    }
    let rejects_unbacked = p.files.iter().filter(|f| f.copies.is_empty()).count();
    let prompt = format!(
        "Delete {} files ({}) from the card{}? They are verified on: {}.",
        p.files.len(),
        gb(p.bytes),
        if rejects_unbacked > 0 {
            format!(", including {rejects_unbacked} rejects with NO backup")
        } else {
            String::new()
        },
        p.files
            .iter()
            .flat_map(|f| f.copies.iter().map(|x| x.remote.as_str()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ")
    );
    let confirmed = confirm_typed(&prompt, "yes")
        || (config()[NONINTERACTIVE_KEY] == json!(true)
            && !std::io::IsTerminal::is_terminal(&std::io::stdin()));
    if !confirmed {
        return Ok((
            4,
            json!({ "plan_id": id, "error": "not confirmed: a person must type 'yes' at a terminal (SPEC §3c #4)", "warnings": warnings }),
        ));
    }
    save_config(&c)?;
    match freecard::apply(&ix, &p).map_err(err(1))? {
        Err(problems) => Ok((
            4,
            json!({ "plan_id": id, "error": "something changed since the plan; nothing was deleted", "problems": problems }),
        )),
        Ok(out) => {
            let code = if out.errors.is_empty() { 0 } else { 3 };
            Ok((
                code,
                json!({ "plan_id": id, "deleted": out.deleted.len(), "bytes": out.bytes, "size": gb(out.bytes),
                        "errors": out.errors, "warnings": warnings }),
            ))
        }
    }
}
