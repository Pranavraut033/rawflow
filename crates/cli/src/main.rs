// SPDX-License-Identifier: GPL-3.0-or-later
//! `rawflow` CLI: a thin wrapper over rawflow-core. See docs/cli.md.
//! With --json every command prints exactly one JSON object on stdout
//! (`{"schema":1,"command":…,"ok":…}`); logs go to stderr.
//! Exit codes: 0 ok, 1 error, 2 bad usage, 3 partial failure, 4 refused-unsafe.

use clap::{Parser, Subcommand};
use rawflow_core::look::EditDoc;
use rawflow_core::lut::Lut;
use rawflow_core::presets;
use rawflow_core::render;
use rawflow_core::shoot;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::ExitCode;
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
    /// Copy every ARW under a card or folder into the cache and index it (never modifies the source).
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
    /// Batch export to JPEG.
    Export {
        /// Only photos never exported or changed since export (the default and only mode in P1).
        #[arg(long)]
        only_left: bool,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        size: Option<u32>,
        /// Photos rendered at once (measured ≈0.7 GB RAM each).
        #[arg(long, default_value_t = 3)]
        jobs: usize,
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
    Backup {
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
    /// Valid bundled presets.
    List,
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
}

/// (exit code, message) for failures.
type Fail = (u8, String);

fn err<E: std::fmt::Display>(code: u8) -> impl Fn(E) -> Fail {
    move |e| (code, e.to_string())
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
        Cmd::Render { .. } => "render",
        Cmd::Export { .. } => "export",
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
        Cmd::Backup { .. } => "backup",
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
            cmd: PresetsCmd::Show { .. },
        } => "presets show",
        Cmd::Presets {
            cmd: PresetsCmd::Validate { .. },
        } => "presets validate",
        Cmd::Presets {
            cmd: PresetsCmd::ImportLut { .. },
        } => "presets import-lut",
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
            let name = cli.shoot.clone().unwrap_or_else(|| default_shoot_name(src));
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
        Cmd::Edit { cmd } => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let (id, edit) = match cmd {
                EditCmd::Set { id, kv } => {
                    let p = ix
                        .get(id)
                        .map_err(err(1))?
                        .ok_or((2, format!("no photo {id} in shoot {name}")))?;
                    let mut e = EditDoc::from_json(&p.edit_json).map_err(err(1))?;
                    for pair in kv {
                        let (k, val) = pair
                            .split_once('=')
                            .ok_or((2, format!("expected key=value, got {pair}")))?;
                        e.set(k, val).map_err(err(2))?;
                    }
                    (id, e)
                }
                EditCmd::Reset { id } => (id, EditDoc::default()),
            };
            if !ix.set_edit(id, &edit.to_json()).map_err(err(1))? {
                return Err((2, format!("no photo {id} in shoot {name}")));
            }
            Ok((
                0,
                json!({ "shoot": name, "id": id, "edit": serde_json::from_str::<Value>(&edit.to_json()).unwrap(), "counts": ix.counts().map_err(err(1))? }),
            ))
        }
        Cmd::Render {
            id,
            out,
            size,
            preset,
        } => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let p = ix
                .get(id)
                .map_err(err(1))?
                .ok_or((2, format!("no photo {id} in shoot {name}")))?;
            let edit = EditDoc::from_json(&p.edit_json).map_err(err(1))?;
            let look = match preset {
                Some(x) => presets::find(x).map_err(err(2))?,
                None => presets::find(&p.preset).map_err(err(1))?,
            };
            let t = Instant::now();
            let info = render::render(
                p.cache_path.as_ref(),
                &look,
                &edit,
                out,
                *size,
                seed(&p.blake3),
            )
            .map_err(err(1))?;
            Ok((
                0,
                json!({ "id": id, "out": out, "info": info, "seconds": round2(t.elapsed().as_secs_f64()) }),
            ))
        }
        Cmd::Export {
            only_left: _,
            out,
            size,
            jobs,
        } => export(cli, out.clone(), *size, (*jobs).max(1)),
        Cmd::Look {
            cmd:
                LookCmd::Auto {
                    ids,
                    no_clip,
                    force,
                },
        } => look_auto(cli, ids, *no_clip, *force),
        Cmd::Models { cmd } => models(cli, cmd),
        Cmd::Backup {
            remote,
            local,
            rejects,
            videos,
        } => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let o = rawflow_core::backup::Opts {
                rejects: *rejects,
                videos: *videos,
            };
            let t = Instant::now();
            let r = match (remote, local) {
                (Some(rm), _) => rawflow_core::backup::backup_rclone(&ix, &name, rm, &o),
                (None, Some(dir)) => rawflow_core::backup::backup_local(&ix, &name, dir, &o),
                _ => unreachable!("clap requires one"),
            }
            .map_err(err(1))?;
            let code = if r.failed.is_empty() { 0 } else { 3 };
            let mut v = serde_json::to_value(&r).unwrap();
            v["shoot"] = json!(name);
            v["seconds"] = json!(round2(t.elapsed().as_secs_f64()));
            Ok((code, v))
        }
        Cmd::FreeCard {
            plan,
            apply,
            rejects_without_backup,
        } => free_card(cli, *plan, apply.as_deref(), *rejects_without_backup),
        Cmd::Config { cmd } => config_cmd(cmd),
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
        } => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let (flag, ids) = args.split_last().unwrap();
            let flag = match flag.as_str() {
                "keep" | "reject" => flag.as_str(),
                "clear" => "",
                f => return Err((2, format!("unknown flag {f}: use keep, reject or clear"))),
            };
            for id in ids {
                if ix.get(id).map_err(err(1))?.is_none() {
                    return Err((2, format!("no photo {id} in shoot {name}")));
                }
            }
            for id in ids {
                ix.set_cull(id, flag).map_err(err(1))?;
            }
            Ok((0, json!({ "shoot": name, "ids": ids, "cull": flag })))
        }
        Cmd::Review {
            out,
            size,
            jobs,
            cull,
        } => review(cli, out, *size, (*jobs).max(1), *cull),
        Cmd::Look {
            cmd: LookCmd::Set { args, strength },
        } => {
            let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
            let (preset_id, ids) = args.split_last().unwrap();
            let look = presets::find(preset_id).map_err(err(2))?;
            if let Some(s) = strength {
                if !(0.0..=1.5).contains(s) {
                    return Err((2, format!("--strength {s} out of range 0..1.5")));
                }
            }
            // Check every id first so a typo changes nothing.
            let photos = ids
                .iter()
                .map(|id| {
                    ix.get(id)
                        .map_err(err(1))?
                        .ok_or((2, format!("no photo {id} in shoot {name}")))
                })
                .collect::<Result<Vec<_>, Fail>>()?;
            for (id, p) in ids.iter().zip(photos) {
                if let Some(s) = strength {
                    let mut e = EditDoc::from_json(&p.edit_json).map_err(err(1))?;
                    e.strength = Some(*s);
                    ix.set_edit(id, &e.to_json()).map_err(err(1))?;
                }
                ix.set_look(
                    id,
                    &look.preset.key(),
                    "manual",
                    Some(&format!("{} — chosen by you", look.preset.name)),
                )
                .map_err(err(1))?;
            }
            Ok((
                0,
                json!({ "shoot": name, "preset": look.preset.key(), "ids": ids, "strength": strength, "counts": ix.counts().map_err(err(1))? }),
            ))
        }
        Cmd::Presets { cmd } => match cmd {
            PresetsCmd::List => {
                let list: Vec<Value> = presets::load_all()
                    .values()
                    .map(|l| {
                        let p = &l.preset;
                        let by: Vec<&str> = p.attribution.authors.iter().map(|a| a.name.as_str()).collect();
                        json!({ "id": p.id, "name": p.name, "version": p.version, "tags": p.tags, "lut": p.lut.is_some(),
                                "by": by, "license": p.attribution.license })
                    })
                    .collect();
                Ok((0, json!({ "dir": presets::presets_dir(), "presets": list })))
            }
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

fn models(cli: &Cli, cmd: &ModelsCmd) -> Result<(u8, Value), Fail> {
    use rawflow_core::{faces, scene, subject};
    // (name, purpose, id, url, bytes, blake3, licence, path)
    let all = [
        (
            "clip",
            "scene detection for look auto",
            scene::MODEL_ID,
            scene::MODEL_URL,
            scene::MODEL_BYTES,
            scene::MODEL_BLAKE3,
            scene::MODEL_LICENSE,
            scene::model_path(),
        ),
        (
            "subject",
            "finds people to lift dark subjects",
            subject::MODEL_ID,
            subject::MODEL_URL,
            subject::MODEL_BYTES,
            subject::MODEL_BLAKE3,
            subject::MODEL_LICENSE,
            subject::model_path(),
        ),
        (
            "animals",
            "finds animals for cull suggest (faces and eyes need no download)",
            faces::YOLOX_ID,
            faces::YOLOX_URL,
            faces::YOLOX_BYTES,
            faces::YOLOX_BLAKE3,
            faces::YOLOX_LICENSE,
            faces::yolox_path(),
        ),
    ];
    let info = |m: &(&str, &str, &str, &str, u64, &str, &str, PathBuf)| {
        json!({ "name": m.0, "purpose": m.1, "model": m.2, "file": m.7, "bytes": m.4, "license": m.6,
                "present": std::fs::metadata(&m.7).is_ok_and(|x| x.len() == m.4) })
    };
    match cmd {
        ModelsCmd::Status => Ok((
            0,
            json!({ "models": all.iter().map(info).collect::<Vec<_>>() }),
        )),
        ModelsCmd::Fetch { name, yes } => {
            let m = all
                .iter()
                .find(|m| m.0 == name)
                .ok_or((2, format!("unknown model {name}")))?;
            #[cfg(not(feature = "clip"))]
            {
                let _ = (yes, cli, m);
                Err((
                    1,
                    "this build has no ONNX models (built without the `clip` feature)".into(),
                ))
            }
            #[cfg(feature = "clip")]
            {
                use std::io::IsTerminal;
                let present = std::fs::metadata(&m.7).is_ok_and(|x| x.len() == m.4);
                if !present && !yes {
                    if cli.json || !std::io::stdin().is_terminal() {
                        return Err((
                            2,
                            format!(
                                "downloading {} MB needs consent: pass --yes",
                                m.4 / 1_000_000
                            ),
                        ));
                    }
                    eprint!(
                        "Download the {} model ({}; {} MB, {}) to {}? [y/N] ",
                        m.0,
                        m.1,
                        m.4 / 1_000_000,
                        m.6,
                        m.7.display()
                    );
                    let mut a = String::new();
                    std::io::stdin().read_line(&mut a).map_err(err(1))?;
                    if !a.trim().eq_ignore_ascii_case("y") {
                        return Err((2, "not downloaded".into()));
                    }
                }
                let p = scene::fetch_model(m.3, m.4, m.5, &m.7).map_err(err(1))?;
                Ok((
                    0,
                    json!({ "name": m.0, "path": p, "verified": true, "model": m.2 }),
                ))
            }
        }
    }
}

/// Facts + (cached) scene scores → rules → look + reason, for each photo not chosen by hand.
fn look_auto(cli: &Cli, ids: &[String], no_clip: bool, force: bool) -> Result<(u8, Value), Fail> {
    use rawflow_core::auto::{decide, read_facts, Rules};
    let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
    let rules = Rules::load().map_err(err(1))?;
    let names: std::collections::BTreeMap<String, String> = presets::load_all()
        .into_iter()
        .map(|(k, l)| (k, l.preset.name))
        .collect();
    let all = ix.all().map_err(err(1))?;
    let photos: Vec<_> = if ids.is_empty() {
        all
    } else {
        for id in ids {
            if !all.iter().any(|p| &p.id == id) {
                return Err((2, format!("no photo {id} in shoot {name}")));
            }
        }
        all.into_iter().filter(|p| ids.contains(&p.id)).collect()
    };
    #[cfg(feature = "clip")]
    let mut model = if no_clip || !rawflow_core::scene::model_present() {
        None
    } else {
        Some(rawflow_core::scene::SceneModel::load().map_err(err(1))?)
    };
    #[cfg(not(feature = "clip"))]
    let model: Option<()> = None;
    let _ = no_clip;
    let clip_on = model.is_some();
    #[cfg(feature = "clip")]
    let mut subject_model = if no_clip || !rawflow_core::subject::model_present() {
        None
    } else {
        Some(rawflow_core::subject::SubjectModel::load().map_err(err(1))?)
    };
    let t = Instant::now();
    let (mut out, mut failed, mut skipped) = (Vec::new(), Vec::new(), 0u32);
    for p in &photos {
        if p.look_source == "manual" && !force {
            skipped += 1;
            continue;
        }
        let res = (|| -> Result<Value, String> {
            let (facts, preview) = read_facts(p.cache_path.as_ref())?;
            let mid = rawflow_core::scene::SCORES_KEY;
            let mut scores: Option<std::collections::BTreeMap<String, f32>> = None;
            if clip_on {
                if let Some(cached) = ix.scene_scores(&p.id, mid).map_err(|e| e.to_string())? {
                    scores = serde_json::from_str(&cached).ok();
                }
                #[cfg(feature = "clip")]
                if scores.is_none() {
                    if let (Some(m), Some(img)) = (model.as_mut(), preview.as_ref()) {
                        let s = m.scores(img)?;
                        ix.put_scene_scores(&p.id, mid, &serde_json::to_string(&s).unwrap())
                            .map_err(|e| e.to_string())?;
                        scores = Some(s);
                    }
                }
            }
            let _ = &preview;
            #[cfg_attr(not(feature = "clip"), allow(unused_mut))]
            let mut d = decide(&rules, &facts, scores.as_ref(), &names);
            let mut e = EditDoc::from_json(&p.edit_json)?;
            e.strength = Some(d.strength);
            #[cfg_attr(not(feature = "clip"), allow(unused_mut))]
            let mut norm = d.normalize.clone();
            #[cfg(feature = "clip")]
            if d.wants_subject {
                if let (Some(m), Some(img)) = (subject_model.as_mut(), preview.as_ref()) {
                    let ev = preview_subject_ev(m, img)?;
                    if ev > 0.05 {
                        norm.subject_lift = Some((ev as f64 * 10.0).round() / 10.0);
                        let note = format!(", people in shadow lifted ~+{ev:.1} EV");
                        d.reason = match d.reason.find(" · ") {
                            Some(k) => format!("{}{note}{}", &d.reason[..k], &d.reason[k..]),
                            None => d.reason + &note,
                        };
                    }
                }
            }
            e.normalize = Some(norm);
            ix.set_edit(&p.id, &e.to_json())
                .map_err(|e| e.to_string())?;
            let key = presets::find(&d.preset)?.preset.key();
            ix.set_look(&p.id, &key, "auto", Some(&d.reason))
                .map_err(|e| e.to_string())?;
            let mut top: Vec<(String, f32)> = scores.unwrap_or_default().into_iter().collect();
            top.sort_by(|a, b| b.1.total_cmp(&a.1));
            top.truncate(3);
            Ok(
                json!({ "id": p.id, "preset": d.preset, "strength": d.strength, "scene": d.scene, "scene_p": d.scene_p,
                       "top": top, "facts": facts, "reason": d.reason }),
            )
        })();
        match res {
            Ok(v) => {
                if !cli.json {
                    eprintln!("{}  {}", p.id, v["reason"].as_str().unwrap_or_default());
                }
                out.push(v)
            }
            Err(e) => failed.push(json!({ "id": p.id, "error": e })),
        }
    }
    let mut by_preset = std::collections::BTreeMap::<String, u32>::new();
    let mut by_scene = std::collections::BTreeMap::<String, u32>::new();
    for v in &out {
        *by_preset
            .entry(v["preset"].as_str().unwrap_or_default().to_string())
            .or_default() += 1;
        *by_scene
            .entry(v["scene"].as_str().unwrap_or_default().to_string())
            .or_default() += 1;
    }
    let code = if failed.is_empty() { 0 } else { 3 };
    Ok((
        code,
        json!({
            "shoot": name, "scene_detection": clip_on, "decided": out.len(), "skipped_manual": skipped, "failed": failed,
            "by_preset": by_preset, "by_scene": by_scene, "seconds": round2(t.elapsed().as_secs_f64()),
            "photos": if cli.json { json!(out) } else { Value::Null },
            "note": if clip_on { Value::Null } else { json!("scene detection off: run `rawflow models fetch clip` for scene-aware looks") },
            "counts": ix.counts().map_err(err(1))?,
        }),
    ))
}

/// Subject lift estimate from the embedded preview (sRGB): mask + linearised luminance on 320².
#[cfg(feature = "clip")]
fn preview_subject_ev(
    m: &mut rawflow_core::subject::SubjectModel,
    img: &image::DynamicImage,
) -> Result<f32, String> {
    use rawflow_core::subject::{lift_ev, stats, SIZE};
    let rgb = img.to_rgb8();
    let small = image::imageops::resize(
        &rgb,
        SIZE as u32,
        SIZE as u32,
        image::imageops::FilterType::Triangle,
    );
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum: Vec<f32> = small
        .pixels()
        .map(|p| 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2]))
        .collect();
    let mask = m.mask(&rgb)?;
    Ok(stats(&mask, &lum).map_or(0.0, |s| lift_ev(&s)))
}

/// Per-photo grain seed from its content hash, so re-exports are byte-identical.
fn seed(blake3_hex: &str) -> u64 {
    u64::from_str_radix(blake3_hex.get(..16).unwrap_or("0"), 16).unwrap_or(0)
}

/// Render pending photos on `jobs` worker threads; the main thread owns the index and
/// records each photo as soon as its JPEG is on disk, so an interrupted run resumes.
fn export(
    cli: &Cli,
    out: Option<PathBuf>,
    size: Option<u32>,
    jobs: usize,
) -> Result<(u8, Value), Fail> {
    let (name, ix) = shoot::open_shoot(cli.shoot.as_deref()).map_err(err(2))?;
    let out = out.unwrap_or_else(|| shoot::default_export_dir(&name));
    std::fs::create_dir_all(&out).map_err(err(1))?;
    let (pending, rejected): (Vec<_>, Vec<_>) = ix
        .pending()
        .map_err(err(1))?
        .into_iter()
        .partition(|p| p.cull != "reject");
    // Never overwrite a file we did not write ourselves (e.g. a camera DSC….JPG on a
    // case-insensitive disk when --out points at the cache or the card).
    let clashes: Vec<String> = pending
        .iter()
        .map(|p| (p, out.join(format!("{}.jpg", p.id))))
        .filter(|(p, d)| d.exists() && p.export_path.as_deref() != Some(&*d.display().to_string()))
        .map(|(_, d)| d.display().to_string())
        .collect();
    if !clashes.is_empty() {
        return Ok((
            4,
            json!({ "shoot": name, "out": out, "error": "refusing to overwrite files rawflow did not export", "refused": clashes }),
        ));
    }
    let looks = presets::load_all();
    let t = Instant::now();
    let queue = std::sync::Mutex::new(pending.iter());
    let (tx, rx) = std::sync::mpsc::channel();
    let mut failed = Vec::new();
    let mut exported = 0u64;
    std::thread::scope(|s| {
        for _ in 0..jobs.min(pending.len()) {
            let tx = tx.clone();
            let (queue, looks, out) = (&queue, &looks, &out);
            s.spawn(move || loop {
                let Some(p) = queue.lock().unwrap().next() else {
                    break;
                };
                let dst = out.join(format!("{}.jpg", p.id));
                let pid = p.preset.split('@').next().unwrap_or_default();
                let res = EditDoc::from_json(&p.edit_json).and_then(|e| {
                    let look = looks
                        .get(pid)
                        .ok_or(format!("preset {pid} not found or invalid"))?;
                    render::render(p.cache_path.as_ref(), look, &e, &dst, size, seed(&p.blake3))
                        .map_err(|e| e.to_string())
                });
                let _ = tx.send((p, dst, res));
            });
        }
        drop(tx);
        for (p, dst, res) in rx {
            match res {
                Ok(_) => match ix.mark_exported(&p.id, &p.edit_hash, &dst.display().to_string()) {
                    Ok(()) => {
                        exported += 1;
                        if !cli.json {
                            eprintln!("[{exported}/{}] {}", pending.len(), p.id);
                        }
                    }
                    Err(e) => failed.push(json!({ "id": p.id, "error": e.to_string() })),
                },
                Err(e) => failed.push(json!({ "id": p.id, "error": e })),
            }
        }
    });
    let code = if failed.is_empty() { 0 } else { 3 };
    Ok((
        code,
        json!({
            "shoot": name, "out": out, "jobs": jobs, "pending": pending.len(), "skipped_rejects": rejected.len(), "exported": exported,
            "failed": failed, "seconds": round2(t.elapsed().as_secs_f64()), "counts": ix.counts().map_err(err(1))?,
        }),
    ))
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// `YYYY-MM-DD` of the oldest ARW's mtime (camera clock), else the folder name.
fn default_shoot_name(src: &std::path::Path) -> String {
    fn oldest(dir: &std::path::Path, best: &mut Option<std::time::SystemTime>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                oldest(&p, best);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")) {
                if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                    *best = Some(best.map_or(m, |b| b.min(m)));
                }
            }
        }
    }
    let mut best = None;
    oldest(src, &mut best);
    match best {
        Some(t) => {
            let days = t
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                / 86_400;
            civil_date(days as i64)
        }
        None => src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "shoot".into()),
    }
}

/// Days since 1970-01-01 → `YYYY-MM-DD` (UTC; Howard Hinnant's algorithm).
fn civil_date(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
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
    let photos = if ids.is_empty() {
        ix.all().map_err(err(1))?
    } else {
        ids.iter()
            .map(|id| {
                ix.get(id)
                    .map_err(err(1))?
                    .ok_or((2, format!("no photo {id} in shoot {name}")))
            })
            .collect::<Result<Vec<_>, Fail>>()?
    };
    let t = cull::Tuning::default();
    let start = Instant::now();
    let queue = std::sync::Mutex::new(photos.iter().enumerate());
    let results = std::sync::Mutex::new(vec![None; photos.len()]);
    let mut failed = Vec::new();
    #[cfg(feature = "clip")]
    let animals = rawflow_core::faces::yolox_present();
    #[cfg(not(feature = "clip"))]
    let animals = false;
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..jobs.min(photos.len()))
            .map(|_| {
                s.spawn(|| {
                    #[cfg(feature = "clip")]
                    let mut det = rawflow_core::faces::Detectors::load().ok();
                    let mut errs = Vec::new();
                    loop {
                        let Some((i, p)) = queue.lock().unwrap().next() else {
                            break;
                        };
                        #[cfg(feature = "clip")]
                        let r = cull::measure(&p.id, p.cache_path.as_ref(), det.as_mut(), &t);
                        #[cfg(not(feature = "clip"))]
                        let r: Result<cull::Measure, String> =
                            Err("built without the `clip` feature".into());
                        match r {
                            Ok(m) => results.lock().unwrap()[i] = Some(m),
                            Err(e) => errs.push(json!({ "id": p.id, "error": e })),
                        }
                    }
                    errs
                })
            })
            .collect();
        for h in hs {
            failed.extend(h.join().unwrap_or_default());
        }
    });
    let ms: Vec<cull::Measure> = results
        .into_inner()
        .unwrap()
        .into_iter()
        .flatten()
        .collect();
    let sugg = cull::decide(&ms, &t);
    let mut tags = std::collections::BTreeMap::<String, u64>::new();
    let mut per = Vec::new();
    for (m, s) in ms.iter().zip(&sugg) {
        *tags.entry(s.tag.clone()).or_default() += 1;
        let js = serde_json::to_string(s).map_err(err(1))?;
        ix.set_suggestion(&m.id, &js).map_err(err(1))?;
        if cli.json {
            per.push(json!({ "id": m.id, "suggestion": s }));
        }
    }
    let code = if failed.is_empty() { 0 } else { 3 };
    let mut v = json!({
        "shoot": name, "measured": ms.len(), "failed": failed, "tags": tags,
        "bursts": sugg.iter().map(|s| s.burst).collect::<std::collections::BTreeSet<_>>().len(),
        "animals_model": animals, "tuning": t, "seconds": round2(start.elapsed().as_secs_f64()),
    });
    if cli.json {
        v["photos"] = json!(per);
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
        let remotes: std::collections::BTreeSet<&str> = p
            .files
            .iter()
            .flat_map(|f| f.copies.iter().map(|c| c.remote.as_str()))
            .collect();
        return Ok((
            0,
            json!({ "shoot": name, "plan_id": p.id, "files": p.files.len(), "bytes": p.bytes, "size": gb(p.bytes),
                    "remotes": remotes, "skipped": p.skipped, "plan_file": freecard::plans_dir().join(format!("{}.json", p.id)),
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
    let has_local = p
        .files
        .iter()
        .any(|f| f.copies.iter().any(|x| x.remote.starts_with("local:")));
    let mut warnings = Vec::new();
    if !has_local {
        let remotes: std::collections::BTreeSet<String> = p
            .files
            .iter()
            .flat_map(|f| f.copies.iter().map(|x| x.remote.clone()))
            .collect();
        for r in remotes {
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

#[cfg(test)]
mod tests {
    #[test]
    fn civil_date_known_days() {
        assert_eq!(super::civil_date(0), "1970-01-01");
        assert_eq!(super::civil_date(20_708), "2026-09-12");
    }
}
