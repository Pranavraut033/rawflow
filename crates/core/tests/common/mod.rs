// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared test helpers (S11 §3.1). Each test binary includes this with `mod common;`.
#![allow(dead_code)] // each binary uses a different subset

use std::io::Write;
use std::path::PathBuf;

#[path = "temp.rs"]
mod temp;
pub use temp::remove_at_end;

/// Skip kinds of S11 §4.
const KINDS: &[&str] = &[
    "gpu",
    "samples",
    "samples-sep",
    "rclone",
    "model",
    "slow",
    "platform",
];

/// Never silent (S11 §4): prints `SKIP <kind>: <reason>` to stderr and appends it to
/// `target/test-skips/<binary>.log`; the caller then returns. Panics with `RAWFLOW_NO_SKIP=1`,
/// for an unknown kind, and for `rclone` when `CI` is set.
pub fn skip(kind: &str, reason: &str) {
    assert!(KINDS.contains(&kind), "unknown skip kind {kind:?}");
    let line = format!("SKIP {kind}: {reason}");
    if std::env::var_os("RAWFLOW_NO_SKIP").is_some_and(|v| v == "1") {
        panic!("{line} (RAWFLOW_NO_SKIP=1)");
    }
    if kind == "rclone" && std::env::var_os("CI").is_some() {
        panic!("{line} (CI must have rclone)");
    }
    eprintln!("{line}");
    let log = skip_log();
    // ponytail: truncated at this binary's first skip, not at process start; a binary that
    // skips nothing leaves its last log. Add a ctor hook if a stale log ever misleads.
    // One lock covers the truncating open and every write, so parallel skips lose no line.
    static FRESH: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut fresh = FRESH.lock().unwrap_or_else(|p| p.into_inner());
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true);
    if *fresh {
        opts.append(true);
    } else {
        opts.write(true).truncate(true);
        *fresh = true;
    }
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = opts.open(&log) {
        let _ = writeln!(f, "{line}");
    }
}

/// `<target>/test-skips/<binary>.log`, from the test executable's own path
/// (`<target>/<profile>/deps/<binary>-<hash>`); `RAWFLOW_SKIP_LOG` overrides it.
pub fn skip_log() -> PathBuf {
    if let Some(p) = std::env::var_os("RAWFLOW_SKIP_LOG") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("tests")
        .to_string();
    let binary = stem.rsplit_once('-').map_or(stem.as_str(), |(b, _)| b);
    let target = exe
        .ancestors()
        .nth(3)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"));
    target.join("test-skips").join(format!("{binary}.log"))
}

/// The real sample set (`RAWFLOW_SAMPLES`), read-only. `Ok(None)` when unset or absent (the
/// caller skips `samples`); an error for any path on the camera card.
pub fn samples_dir() -> Result<Option<PathBuf>, String> {
    let var = std::env::var_os("RAWFLOW_SAMPLES");
    samples_dir_from(var.as_deref().and_then(|v| v.to_str()))
}

/// `samples_dir` for a given value of `RAWFLOW_SAMPLES` (pure, so tests set no global state).
pub fn samples_dir_from(var: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(p) = var.map(PathBuf::from) else {
        return Ok(None);
    };
    if p.starts_with("/Volumes/Sony A6100") {
        return Err(format!(
            "{} is the camera card; never use it as a sample set",
            p.display()
        ));
    }
    Ok(p.is_dir().then_some(p))
}

/// A fresh temp dir, removed when the test ends. ponytail: std only (pid + counter + nanos), no `tempfile` dependency.
pub fn tmp_dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir =
        std::env::temp_dir().join(format!("rawflow-{tag}-{}-{n}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    remove_at_end(&dir);
    dir
}

/// Kill test, parent half (S11 §2.3): re-runs test `test_name` of this binary as a child with
/// `RAWFLOW_KILL_CHILD=<tmpdir>` and `RAWFLOW_FAILPOINTS=<point>=abort` (`name@N` gives
/// `name=abort@N`), asserts it died by SIGABRT, and returns the temp dir for the parent's asserts.
pub fn kill_rerun(test_name: &str, point: &str) -> PathBuf {
    let dir = tmp_dir("kill");
    let spec = match point.split_once('@') {
        Some((name, n)) => format!("{name}=abort@{n}"),
        None => format!("{point}=abort"),
    };
    let status = std::process::Command::new(std::env::current_exe().expect("current_exe"))
        .args(["--exact", test_name, "--test-threads=1"])
        .env("RAWFLOW_KILL_CHILD", &dir)
        .env("RAWFLOW_FAILPOINTS", &spec)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("spawn child");
    assert!(!status.success(), "child of {test_name} exited normally");
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(6), "child of {test_name}: {status}");
    }
    dir
}

/// Kill test, child half: the temp dir when this process is the child of `kill_rerun`.
pub fn kill_child() -> Option<PathBuf> {
    std::env::var_os("RAWFLOW_KILL_CHILD").map(PathBuf::from)
}

/// S11 §2.5: two RGB f32 (0..1) frames `(w, h, interleaved px)` differ by at most 1/255 per
/// channel. The error names the first pixel and channel that is further apart.
pub fn invisible_check(a: (u32, u32, &[f32]), b: (u32, u32, &[f32])) -> Result<(), String> {
    if (a.0, a.1) != (b.0, b.1) || a.2.len() != b.2.len() || a.2.len() != (a.0 * a.1 * 3) as usize {
        return Err(format!(
            "frame shapes differ: {}x{} ({} values) vs {}x{} ({} values)",
            a.0,
            a.1,
            a.2.len(),
            b.0,
            b.1,
            b.2.len()
        ));
    }
    // ponytail: a hair of slack so exactly 1/255 in f32 arithmetic passes.
    let bound = 1.0 / 255.0 + 1e-6;
    for (i, (x, y)) in a.2.iter().zip(b.2).enumerate() {
        let d = (x - y).abs();
        if d.is_nan() || d > bound {
            let (px, ch) = (i / 3, ["r", "g", "b"][i % 3]);
            return Err(format!(
                "pixel ({}, {}) channel {ch}: {x} vs {y}, diff {:.2}/255",
                px as u32 % a.0,
                px as u32 / a.0,
                d * 255.0
            ));
        }
    }
    Ok(())
}

/// S11 §2.5: checks `fast` against `exact` on every f32 bit pattern in `range` (both ends
/// included, `0 <= lo <= hi`). `Ok(max abs error)`, or an error naming the first input found
/// over `bound` (the smallest such bit pattern is not guaranteed; any one is reported).
/// ponytail: `Sync` closures and rayon over bit-pattern chunks, because a debug build needs
/// ~10^9 evaluations for [0, 1].
pub fn sweep(
    range: (f32, f32),
    exact: impl Fn(f32) -> f32 + Sync,
    fast: impl Fn(f32) -> f32 + Sync,
    bound: f32,
) -> Result<f32, String> {
    use rayon::prelude::*;
    let (lo, hi) = (range.0.to_bits(), range.1.to_bits());
    // Bit order equals value order only for non-negative floats; -0.0 has the sign bit set.
    if range.0.is_sign_negative()
        || range.1.is_sign_negative()
        || !(range.0 <= range.1 && range.1.is_finite())
    {
        return Err(format!("bad sweep range {range:?}"));
    }
    const CHUNK: u32 = 1 << 16;
    let chunks = (u64::from(hi - lo) / u64::from(CHUNK)) + 1;
    (0..chunks)
        .into_par_iter()
        .map(|c| {
            let start = lo + (c as u32) * CHUNK;
            let end = start.saturating_add(CHUNK - 1).min(hi);
            let mut max = 0f32;
            for bits in start..=end {
                let x = f32::from_bits(bits);
                let e = (exact(x) - fast(x)).abs();
                if e.is_nan() || e > bound {
                    return Err(format!("x = {x:e}: error {e} over bound {bound}"));
                }
                max = max.max(e);
            }
            Ok(max)
        })
        .try_reduce(|| 0f32, |a, b| Ok(a.max(b)))
}

/// Sony A6100's colour with the as-shot coefficients `wb`.
pub fn sony_cam(wb: [f32; 3]) -> rawflow_core::render::CamColor {
    rawflow_core::render::CamColor {
        xyz2cam: [
            [0.7657, -0.2847, -0.0607],
            [-0.4083, 1.1966, 0.2389],
            [-0.0684, 0.1418, 0.5844],
        ],
        wb,
        top: [1.0; 3],
    }
}

/// A one-row Sony A6100 RAW of camera RGB pixels (1.0 = white level). Without `d65` its matrix is for illuminant A.
pub fn raw_row(px: &[[f32; 3]], wb: [f32; 3], d65: bool) -> rawler::RawImage {
    use rawler::imgop::xyz::Illuminant;
    use rawler::rawimage::{BlackLevel, RawImageData, RawPhotometricInterpretation, WhiteLevel};
    let illu = if d65 { Illuminant::D65 } else { Illuminant::A };
    let cam = rawler::decoders::Camera {
        color_matrix: [(illu, sony_cam(wb).xyz2cam.concat())].into(),
        ..Default::default()
    };
    rawler::RawImage::new_with_data(
        cam,
        RawImageData::Float(px.concat()),
        px.len() * 3,
        1,
        3,
        [wb[0], wb[1], wb[2], f32::NAN],
        RawPhotometricInterpretation::LinearRaw,
        Some(BlackLevel::zero(1, 1, 3)),
        Some(WhiteLevel(vec![1; 3])),
        false,
    )
}
