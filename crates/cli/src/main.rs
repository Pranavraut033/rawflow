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
        Cmd::Look { .. } => "look set",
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
                        json!({ "id": p.id, "state": state, "preset": p.preset,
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
                ix.set_preset(id, &look.preset.key()).map_err(err(1))?;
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
    let pending = ix.pending().map_err(err(1))?;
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
            "shoot": name, "out": out, "jobs": jobs, "pending": pending.len(), "exported": exported,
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

#[cfg(test)]
mod tests {
    #[test]
    fn civil_date_known_days() {
        assert_eq!(super::civil_date(0), "1970-01-01");
        assert_eq!(super::civil_date(20_708), "2026-09-12");
    }
}
