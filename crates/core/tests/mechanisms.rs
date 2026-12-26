// SPDX-License-Identifier: GPL-3.0-or-later
//! S11 mechanisms (A1, A8 half, A10, A11, A12, A16, A17): failpoints off in the CLI, the A/B
//! compare step, `invisible_check`, `sweep`, `skip`.

mod common;

use common::{invisible_check, sweep};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Every name of the S11 §3.4 failpoint registry.
const FAILPOINTS: &[&str] = &[
    "preview.gpu_fail",
    "preview.alloc_fail",
    "preview.no_adapter",
    "remove_folder.mid",
    "merge_folders.mid",
    "commit_batch.mid",
    "undo_batch.mid",
    "export.after_hash",
    "migrate_v1.after_index",
    "commit.in_tx",
    "migrate_v1.mid_copy",
    "scan.after_row",
    "hash_pending.before_move",
    "hash_pending.mid_stat",
    "library_copy.before_rename",
    "library_restore.before_swap",
    "library_restore.after_swap",
    "install.after_cube",
    "delete.after_tombstone",
    "delete.after_json",
    "sync_upload.after_part",
    "remove_from_cloud_apply.after_tombstone",
    "sync_run.after_sidecar",
    "sync_run.after_apply_remote",
    "sync_run.after_merge",
    "export.after_tmp",
    "export.after_rename",
    "export.before_render",
    "record_export.before_row",
    "app_command.before_call",
    "app_job.before_body",
    "migrate_v1.before_start",
    "upscale.alloc_fail",
    "upscale.after_sidecar",
    "trips.merge.mid",
    "trips.rename.after_move",
    "trips.rename.after_index",
    "backup.restore.mid",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || {
            let exe = std::env::current_exe().unwrap();
            exe.ancestors().nth(3).unwrap().to_path_buf()
        },
        PathBuf::from,
    )
}

/// Build `rawflow-cli` (optionally with `failpoints`) into `dir`; the names `strings -a` finds.
fn cli_strings(dir: &Path, failpoints: bool) -> String {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args(["build", "-q", "-p", "rawflow-cli", "--target-dir"])
        .arg(dir)
        .current_dir(root());
    if failpoints {
        cmd.args(["--features", "failpoints"]);
    }
    assert!(cmd.status().unwrap().success(), "cli build failed");
    let out = Command::new("strings")
        .arg("-a")
        .arg(dir.join("debug/rawflow"))
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Build the `fp_mechanisms` test binary (optionally with `failpoints`) into `dir`; its strings.
fn probe_test_strings(dir: &Path, failpoints: bool) -> String {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args([
        "test",
        "--no-run",
        "-p",
        "rawflow-core",
        "--test",
        "fp_mechanisms",
    ])
    .arg("--target-dir")
    .arg(dir)
    .current_dir(root());
    if failpoints {
        cmd.args(["--features", "failpoints"]);
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "test build failed");
    // cargo prints `Executable tests/fp_mechanisms.rs (<path>)` on stderr.
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let line = err
        .lines()
        .find(|l| l.contains("fp_mechanisms.rs ("))
        .unwrap_or_else(|| panic!("no executable line in: {err}"));
    let path = line
        .split_once('(')
        .unwrap()
        .1
        .trim_end()
        .trim_end_matches(')');
    let out = Command::new("strings")
        .arg("-a")
        .arg(root().join(path))
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn s11_a1_probe_name_only_with_the_feature() {
    // Non-vacuous half of A1 while the CLI links no failpoint site: the macro's own expansion.
    // ponytail: without the feature `fp_mechanisms.rs` is cfg'd to an empty crate, so the
    // "absent" side is weak; the CLI test below becomes the strong check once the CLI links
    // a site (Phase 2, export or library).
    let dir = target_dir().join("s11-a1");
    assert!(probe_test_strings(&dir, true).contains("probe.a"));
    assert!(!probe_test_strings(&dir, false).contains("probe.a"));
}

#[test]
fn s11_a1_failpoint_names_only_with_the_feature() {
    let dir = target_dir().join("s11-a1");
    let off = cli_strings(&dir, false);
    let on = cli_strings(&dir, true);
    // The tool works: a CLI string is in both.
    assert!(off.contains("Batch export to JPEG") && on.contains("Batch export to JPEG"));
    let hits_off: Vec<_> = FAILPOINTS.iter().filter(|n| off.contains(*n)).collect();
    assert!(hits_off.is_empty(), "without the feature: {hits_off:?}");
    let hits_on: Vec<_> = FAILPOINTS.iter().filter(|n| on.contains(*n)).collect();
    eprintln!("failpoint names in the CLI with the feature: {hits_on:?}");
    // ponytail: if the CLI links no failpoint site yet (Phase 1: the sites are in core modules
    // the CLI may not call), the "with feature" half passes with an empty list; reported, not
    // skipped. Tighten to `!hits_on.is_empty()` once the CLI reaches export or library.
}

// S11-A8 half: nothing is set in this (non-fp_) binary, so no action is visible.
#[cfg(feature = "failpoints")]
#[test]
fn s11_a8_no_foreign_action() {
    assert!(!rawflow_core::failpoint::hit("probe.a"));
}

fn ab_compare(a: &Path, b: &Path) -> (bool, String) {
    let out = Command::new("bash")
        .args(["tools/ab-compare.sh", "--compare"])
        .arg(a)
        .arg(b)
        .current_dir(root())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn a_test_leaves_no_temp_folder_behind_when_it_fails() {
    let (tx, rx) = std::sync::mpsc::channel();
    let failed = std::thread::spawn(move || {
        let dir = common::tmp_dir("gone");
        std::fs::write(dir.join("a"), b"a").unwrap();
        tx.send(dir).unwrap();
        std::panic::resume_unwind(Box::new("a failing test"));
    });
    assert!(failed.join().is_err());
    assert!(!rx.recv().unwrap().exists());
}

#[test]
fn s11_a10_compare_flags_a_changed_byte() {
    let (a, b) = (common::tmp_dir("a10-a"), common::tmp_dir("a10-b"));
    for d in [&a, &b] {
        for (sub, name) in [("t1", "p1.jpg"), ("tdefault", "p1.jpg"), ("t1", "p2.jpg")] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
            std::fs::write(d.join(sub).join(name), [1u8, 2, 3, 4]).unwrap();
        }
    }
    let (ok, text) = ab_compare(&a, &b);
    assert!(ok, "{text}");

    // A one-byte change visible only in the 1-thread tree is flagged and named.
    let file = b.join("t1/p1.jpg");
    std::fs::write(&file, [1u8, 2, 3, 5]).unwrap();
    let (ok, text) = ab_compare(&a, &b);
    assert!(!ok && text.contains("t1/p1.jpg"), "{text}");
    assert!(!text.contains("tdefault/p1.jpg"), "{text}");

    // Restored: equal again.
    std::fs::write(&file, [1u8, 2, 3, 4]).unwrap();
    let (ok, text) = ab_compare(&a, &b);
    assert!(ok, "{text}");

    // A file missing on one side is named too.
    std::fs::remove_file(b.join("t1/p2.jpg")).unwrap();
    let (ok, text) = ab_compare(&a, &b);
    assert!(!ok && text.contains("t1/p2.jpg"), "{text}");
    let _ = std::fs::remove_dir_all(a);
    let _ = std::fs::remove_dir_all(b);
}

fn frame(w: u32, h: u32, f: impl Fn(u32, u32, usize) -> f32) -> Vec<f32> {
    (0..w * h * 3)
        .map(|i| f((i / 3) % w, (i / 3) / w, (i % 3) as usize))
        .collect()
}

#[test]
fn s11_a11_invisible_check() {
    let (w, h) = (4, 3);
    let a = frame(w, h, |x, y, _| (x + y) as f32 / 8.0);
    let mut b = a.clone();
    // 2/255 in one channel (pixel (2, 1), blue).
    b[(w as usize + 2) * 3 + 2] += 2.0 / 255.0;
    let err = invisible_check((w, h, &a), (w, h, &b)).unwrap_err();
    assert!(err.contains("(2, 1)") && err.contains("channel b"), "{err}");
    // 1/255 everywhere passes.
    let c: Vec<f32> = a.iter().map(|v| v + 1.0 / 255.0).collect();
    invisible_check((w, h, &a), (w, h, &c)).unwrap();
    assert!(invisible_check((w, h, &a), (h, w, &a)).is_err());
}

fn srgb_encode(x: f32) -> f32 {
    let x = f64::from(x);
    (if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }) as f32
}

/// 4096 entries over [0, 1], linear interpolation; `bias` added to every entry.
fn table(bias: f32) -> impl Fn(f32) -> f32 + Sync {
    let t: Vec<f32> = (0..4096)
        .map(|i| srgb_encode(i as f32 / 4095.0) + bias)
        .collect();
    move |x| {
        let p = x.clamp(0.0, 1.0) * 4095.0;
        let i = (p as usize).min(4094);
        let f = p - i as f32;
        t[i] * (1.0 - f) + t[i + 1] * f
    }
}

#[test]
fn s11_a12_sweep_every_bit_pattern() {
    let bound = 1.0 / 4096.0;
    // 1/300 after encoding is over the bound.
    let err = sweep((0.0, 1.0), srgb_encode, table(1.0 / 300.0), bound).unwrap_err();
    assert!(err.contains("over bound"), "{err}");
    // 4096 entries with interpolation pass; print the measured maximum.
    let max = sweep((0.0, 1.0), srgb_encode, table(0.0), bound).unwrap();
    eprintln!("sRGB encode, 4096-entry table: max error {max:e} (bound {bound:e})");
    assert!(max > 0.0 && max <= bound);
}

#[test]
fn s11_a12_sweep_pass_can_still_fail_invisible_check() {
    // Shows only that `invisible_check` catches an error the swept range does not cover (the
    // last entry is 2/255 high; the sweep of (0.5, 0.99) misses it, an image with 1.0 does
    // not). It is not a lookup that passes the full 1/4096 sweep and still differs by 2/255.
    let mut t: Vec<f32> = (0..4096).map(|i| srgb_encode(i as f32 / 4095.0)).collect();
    t[4095] += 2.0 / 255.0;
    let fast = move |x: f32| {
        let p = x.clamp(0.0, 1.0) * 4095.0;
        let i = (p as usize).min(4094);
        let f = p - i as f32;
        t[i] * (1.0 - f) + t[i + 1] * f
    };
    sweep((0.5, 0.99), srgb_encode, &fast, 1.0 / 4096.0).unwrap();
    let xs = [0.25f32, 0.5, 1.0];
    let a: Vec<f32> = xs.iter().flat_map(|&x| [srgb_encode(x); 3]).collect();
    let b: Vec<f32> = xs.iter().flat_map(|&x| [fast(x); 3]).collect();
    let err = invisible_check((3, 1, &a), (3, 1, &b)).unwrap_err();
    assert!(err.contains("pixel (2, 0)"), "{err}");
}

/// Child of `s11_a16_skip`: does nothing unless `RAWFLOW_A16_CHILD` names a skip call.
#[test]
fn s11_a16_child() {
    match std::env::var("RAWFLOW_A16_CHILD").as_deref() {
        Ok("gpu") => common::skip("gpu", "no adapter"),
        Ok("rclone") => common::skip("rclone", "no rclone"),
        Ok("bogus") => common::skip("bogus", "unknown kind"),
        _ => {}
    }
}

#[test]
fn s11_a16_skip() {
    // The children log to a temp file, so the real `test-skips/mechanisms.log` gets no fake line.
    let log = common::tmp_dir("a16").join("skips.log");
    let run = |what: &str, env: &[(&str, &str)], unset: &[&str]| {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "s11_a16_child",
            "--test-threads=1",
            "--nocapture",
        ])
        .env("RAWFLOW_A16_CHILD", what)
        .env("RAWFLOW_SKIP_LOG", &log)
        .env_remove("RAWFLOW_NO_SKIP");
        for k in unset {
            cmd.env_remove(k);
        }
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    std::fs::write(&log, "STALE\n").unwrap();
    let (ok, err) = run("gpu", &[], &[]);
    assert!(ok && err.contains("SKIP gpu: no adapter"), "{err}");
    // The child truncated the stale log and added its line.
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.contains("SKIP gpu: no adapter") && !text.contains("STALE"),
        "{text}"
    );
    // RAWFLOW_NO_SKIP=1 panics.
    let (ok, err) = run("gpu", &[("RAWFLOW_NO_SKIP", "1")], &[]);
    assert!(!ok && err.contains("(RAWFLOW_NO_SKIP=1)"), "{err}");
    // rclone panics when CI is set, skips otherwise.
    let (ok, err) = run("rclone", &[("CI", "1")], &[]);
    assert!(!ok && err.contains("CI must have rclone"), "{err}");
    assert!(run("rclone", &[], &["CI"]).0);
    // An unknown kind panics.
    let (ok, err) = run("bogus", &[], &[]);
    assert!(!ok && err.contains("unknown skip kind"), "{err}");
    let _ = std::fs::remove_dir_all(log.parent().unwrap());
}

#[test]
fn s11_a17_card_path_is_an_error() {
    assert!(common::samples_dir_from(Some("/Volumes/Sony A6100/DCIM")).is_err());
    assert_eq!(common::samples_dir_from(None), Ok(None));
}

// S11-A9: the A/B harness end to end, HEAD against itself, on 3 sample RAWs copied to a temp dir.
// Two release builds, so it runs only with RAWFLOW_AB=1 (phase exit on the owner's Mac); CI skips.
#[test]
fn s11_a9_ab_harness_head_vs_head_is_equal() {
    if std::env::var_os("RAWFLOW_AB").is_none_or(|v| v != "1") {
        return common::skip("slow", "S11-A9 builds twice; set RAWFLOW_AB=1");
    }
    let Some(dir) = common::samples_dir().unwrap() else {
        return common::skip("samples", "RAWFLOW_SAMPLES not set");
    };
    let photos = common::tmp_dir("a9-photos");
    let mut raws: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    for p in raws.iter().take(3) {
        std::fs::copy(p, photos.join(p.file_name().unwrap())).unwrap();
    }
    let out = Command::new("bash")
        .args(["tools/ab-compare.sh", "HEAD", "HEAD"])
        .arg(&photos)
        .current_dir(root())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("A/B: all equal"), "{text}");
    let _ = std::fs::remove_dir_all(&photos);
}
