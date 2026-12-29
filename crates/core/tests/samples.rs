// SPDX-License-Identifier: GPL-3.0-or-later
//! S11-A17 and the sample set's own sanity. Set `RAWFLOW_SAMPLES` to the sample folder; unset,
//! every test that needs it prints its skip notice. The folder is only ever read.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

/// Serialises the tests that render, because `render::set_exact_math` is process-wide; the previous
/// value is restored when the guard drops, also on panic.
struct MathGuard {
    _lock: MutexGuard<'static, ()>,
    prev: bool,
}

fn lock() -> MathGuard {
    let _lock = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let prev = rawflow_core::render::exact_math();
    MathGuard { _lock, prev }
}

impl Drop for MathGuard {
    fn drop(&mut self) {
        rawflow_core::render::set_exact_math(self.prev);
    }
}

/// Every file under `dir` with its BLAKE3, sorted by path.
fn snapshot(dir: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            // Hidden files (`.DS_Store`, AppleDouble `._*`) are not samples; never read them.
            if p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let h = blake3::hash(&std::fs::read(&p).unwrap())
                .to_hex()
                .to_string();
            (p, h)
        })
        .collect()
}

fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The sample folder, or `None` after printing the skip notice.
fn samples_or_skip() -> Option<PathBuf> {
    match common::samples_dir().unwrap() {
        Some(d) => Some(d),
        None => {
            common::skip("samples", "RAWFLOW_SAMPLES unset or not a folder");
            None
        }
    }
}

#[test]
fn s11_a17_card_path_is_an_error() {
    assert!(common::samples_dir_from(Some("/Volumes/Sony A6100")).is_err());
    assert!(common::samples_dir_from(Some("/Volumes/Sony A6100/DCIM/100MSDCF")).is_err());
    assert_eq!(common::samples_dir_from(None), Ok(None));
    assert_eq!(
        common::samples_dir_from(Some("/nonexistent/rawflow-samples")),
        Ok(None)
    );
}

#[test]
fn s11_a17_samples_listing() {
    let Some(dir) = samples_or_skip() else { return };
    let snap = snapshot(&dir);
    assert!(!snap.is_empty(), "{} holds no file", dir.display());
    assert!(
        snap.iter().any(|(p, _)| ext(p) == "arw"),
        "{} holds no ARW",
        dir.display()
    );
}

#[test]
fn s11_a17_samples_untouched_by_reading() {
    let Some(dir) = samples_or_skip() else { return };
    let before = snapshot(&dir);
    for (p, _) in &before {
        match ext(p).as_str() {
            "arw" => {
                use rawler::decoders::RawDecodeParams;
                use rawler::rawsource::RawSource;
                let src = RawSource::new(p).unwrap();
                let dec = rawler::get_decoder(&src).unwrap();
                let params = RawDecodeParams::default();
                dec.raw_metadata(&src, &params)
                    .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                dec.raw_image(&src, &params, false)
                    .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            }
            "jpg" | "jpeg" => {
                image::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            }
            _ => {} // hashed and listed, not decoded
        }
    }
    assert_eq!(before, snapshot(&dir), "the sample set changed");
}

// ---------- S02 stage 1 on real RAWs, S11-A13 on full-size frames, multi-maker decode ----------

use rawflow_core::edit::EditDoc;
use rawflow_core::render::{self, WbPreset};

fn arws(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| ext(p) == "arw")
        .collect();
    v.sort();
    v
}

/// What v1's `decode` made of a RAW: rawler's linear develop, as-shot white balance.
fn v1_decode(p: &Path) -> Vec<[f32; 3]> {
    rawler_px(p, true)
}

/// The sensor data of `p`.
fn sensor(p: &Path) -> rawler::RawImage {
    let src = rawler::rawsource::RawSource::new(p).unwrap();
    let dec = rawler::get_decoder(&src).unwrap();
    let params = rawler::decoders::RawDecodeParams::default();
    dec.raw_image(&src, &params, false).unwrap()
}

/// rawler's linear develop of `p`, or with `calibrated` false the camera RGB it starts from.
fn rawler_px(p: &Path, calibrated: bool) -> Vec<[f32; 3]> {
    develop_px(&sensor(p), calibrated)
}

fn develop_px(raw: &rawler::RawImage, calibrated: bool) -> Vec<[f32; 3]> {
    use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
    let mut steps = vec![
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::CropActiveArea,
        ProcessingStep::CropDefault,
    ];
    if calibrated {
        steps.extend([ProcessingStep::WhiteBalance, ProcessingStep::Calibrate]);
    }
    match RawDevelop::new_with(&steps)
        .develop_intermediate(raw)
        .unwrap()
    {
        Intermediate::ThreeColor(img) => img.data,
        _ => panic!("not a three-colour image"),
    }
}

fn mean_rb(px: &[[f32; 3]]) -> f64 {
    let (r, b) = px.iter().fold((0f64, 0f64), |(r, b), p| {
        (r + f64::from(p[0]), b + f64::from(p[2]))
    });
    r / b
}

/// Every pixel of `new` (the decode of `f`) is v1's, bit for bit, unless a camera channel is above 0.90 (where
/// rebuilding starts) or the result is above 1.0 (where rawler compressed it). Returns how many are.
fn assert_v1_below_clipping(f: &Path, new: &[[f32; 3]], v1: &[[f32; 3]]) -> usize {
    let cam = rawler_px(f, false);
    assert_eq!((new.len(), cam.len()), (v1.len(), v1.len()), "{f:?}");
    let mut above = 0;
    for (i, ((n, o), c)) in new.iter().zip(v1).zip(&cam).enumerate() {
        if n.iter().any(|&v| v > 1.0) || c.iter().any(|&v| v > 0.9) {
            above += 1;
        } else {
            // rawler clamped at 0; the decode keeps what is below for `wb_preset`, and stage 2 clamps it.
            assert_eq!(n.map(|c| c.max(0.0)), *o, "{f:?}: pixel {i}");
        }
    }
    above
}

/// The other makers' samples, and three ARWs (from the second, which clips nothing) or, in a release build, all of
/// them: several decodes a file are slow in debug.
fn some_raws(dir: &Path) -> Vec<PathBuf> {
    let step = if cfg!(debug_assertions) { 11 } else { 1 };
    let mut files: Vec<PathBuf> = arws(dir).into_iter().skip(1 % step).step_by(step).collect();
    if let Some(m) = std::env::var_os("RAWFLOW_SAMPLES_MAKERS").map(PathBuf::from) {
        let raws = ["cr2", "nef", "orf", "rw2", "pef"];
        let all = std::fs::read_dir(m).into_iter().flatten().flatten();
        files.extend(
            all.map(|e| e.path())
                .filter(|p| raws.contains(&ext(p).as_str())),
        );
    }
    files
}

/// S02-A59 on real files: v1's decode below clipping, and at least one whole file with nothing above it.
/// Prints auto EV before and after (docs/spikes.md).
#[test]
fn s02_a59_samples_decode_as_before_below_clipping() {
    let _g = lock();
    let Some(dir) = samples_or_skip() else { return };
    let files = some_raws(&dir);
    let mut same = 0;
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let (new, v1) = (render::decode(f).unwrap().px, v1_decode(f));
        let above = assert_v1_below_clipping(f, &new, &v1);
        same += usize::from(
            new.iter()
                .zip(&v1)
                .all(|(n, o)| n.map(|c| c.max(0.0)) == *o),
        );
        println!(
            "S02-A59 {name}: {:.3} % at or near clipping, auto EV {:+.3} -> {:+.3}",
            100.0 * above as f64 / new.len() as f64,
            render::auto_exposure_ev(&v1),
            render::auto_exposure_ev(&new)
        );
    }
    println!("S02-A59: {same} of {} files are v1's bytes", files.len());
    assert!(same > 0, "no sample decodes exactly as v1");
}

/// S02-A68 on real files: a photo that clips nothing has no level of its own, not even with its brightest value just
/// under the white level. And with the white level of a clipped photo raised, so that its sensor stops at 0.90, 0.93 or
/// 0.95 of it, the level is found and what is blown stays neutral, as shot and under a preset.
#[test]
fn s02_a68_samples_that_stop_below_the_white_level() {
    let _g = lock();
    let Some(dir) = samples_or_skip() else { return };
    let (mut clipped, mut clean) = (0, 0);
    for f in &some_raws(&dir) {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let raw = sensor(f);
        let cam = develop_px(&raw, false);
        let mut all: Vec<f32> = cam.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
        let at = all.len() - 1 - all.len() / 20_000;
        let end = *all.select_nth_unstable_by(at, f32::total_cmp).1;
        let top = render::linear_from_raw(&raw).unwrap().cam.unwrap().top;
        // rawler's white level moved so that `from` lands on `to`.
        let moved = |from: f32, to: f32| {
            let mut raw = raw.clone();
            let black = raw.blacklevel.as_bayer_array()[0];
            for w in &mut raw.whitelevel.0 {
                *w = (black + (*w as f32 - black) * from / to).round() as u32;
            }
            raw
        };
        assert!(top.iter().all(|t| *t >= 1.0), "{name}: {top:?}");
        if end < 0.98 {
            clean += 1;
            assert_eq!(top, [1.0; 3], "{name}");
            for to in [0.90, 0.95] {
                let lin = render::linear_from_raw(&moved(end, to)).unwrap();
                assert_eq!(lin.cam.unwrap().top, [1.0; 3], "{name}, ends at {to}");
            }
            println!("S02-A68 {name}: ends at {end:.3}, not clipped");
            continue;
        }
        if top == [1.0; 3] {
            continue; // stops at the white level itself, or too few pixels say where
        }
        clipped += 1;
        for to in [0.90, 0.93, 0.95] {
            let raw = moved(top[1], to);
            let lin = render::linear_from_raw(&raw).unwrap();
            let found = lin.cam.unwrap().top;
            assert!(
                found.iter().all(|t| (t - to).abs() < 0.004),
                "{name} at {to}: {found:?}"
            );
            let cam = develop_px(&raw, false);
            let day = render::CamWb::new(&lin, WbPreset::Daylight).unwrap();
            // Every channel at the level: blown, so neutral. Green alone at it: never the lowest, which reads as magenta.
            let (mut n, mut tint, mut magenta) = (0, 0f32, 0f32);
            for (p, c) in lin.px.iter().zip(&cam).filter(|(_, c)| c[1] >= 0.99 * to) {
                let blown = c.iter().all(|v| *v >= 0.99 * to);
                n += usize::from(blown);
                for [r, g, b] in [*p, day.apply(*p)] {
                    magenta = magenta.max(r.min(b) - g);
                    if blown {
                        let hi = r.max(g).max(b);
                        tint = tint.max((hi - r.min(g).min(b)) / hi);
                    }
                }
            }
            println!(
                "S02-A68 {name} at {to}: found {found:.3?}, {n} blown pixels, tint {tint:.4}, magenta {magenta:.4}"
            );
            assert!(tint < 0.01 && magenta < 0.001, "{name} at {to}");
        }
    }
    println!("S02-A68: {clipped} clipped files, {clean} clean ones");
    assert!(clipped > 0 && clean > 0);
}

/// S02-A23: `as_shot` is v1's decode below clipping; the presets are ordered by colour temperature and repeatable.
#[test]
fn s02_a23_wb_presets_are_ordered() {
    let _g = lock();
    let Some(dir) = samples_or_skip() else { return };
    let Some(arw) = arws(&dir).into_iter().next() else {
        return common::skip("samples", "no ARW in RAWFLOW_SAMPLES; S02-A23");
    };
    let mut as_shot = render::decode(&arw).unwrap();
    assert_v1_below_clipping(&arw, &as_shot.px, &v1_decode(&arw));
    assert!(as_shot.raw && as_shot.cam.is_some());
    // Tungsten 2850 K, fluorescent 3800 K, daylight 5500 K, flash 6000 K, cloudy 6500 K, shade 7500 K.
    let order = [
        WbPreset::Tungsten,
        WbPreset::Fluorescent,
        WbPreset::Daylight,
        WbPreset::Flash,
        WbPreset::Cloudy,
        WbPreset::Shade,
    ];
    let mut means = Vec::new();
    let px = std::mem::take(&mut as_shot.px);
    for wb in order {
        let cam = render::CamWb::new(&as_shot, wb).unwrap();
        let on = || -> Vec<[f32; 3]> { px.iter().map(|p| cam.apply(*p)).collect() };
        let a = on();
        assert!(a == on(), "{wb:?} renders differently on a second run");
        means.push(mean_rb(&a));
    }
    println!("S02-A23 mean R/B tungsten→shade: {means:.4?}");
    // S02 §5 A23 words this as "falls"; measured, it rises (warm light is neutralised by less red, so the
    // R/B gain grows with the colour temperature). The direction is asserted as measured.
    assert!(
        means.windows(2).all(|w| w[1] > w[0]),
        "mean R/B must rise strictly from tungsten to shade: {means:?}"
    );
}

/// S02-A48 (sample clause): an ARW cut to its first 4096 bytes is an error, never a frame, never a panic.
#[test]
fn s02_a48_truncated_arw() {
    let _g = lock();
    let Some(dir) = samples_or_skip() else { return };
    let Some(arw) = arws(&dir).into_iter().next() else {
        return common::skip("samples", "no ARW in RAWFLOW_SAMPLES; S02-A48");
    };
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    std::fs::File::open(&arw)
        .unwrap()
        .read_exact(&mut head)
        .unwrap();
    let cut = common::tmp_dir("a48").join("cut.arw");
    std::fs::write(&cut, &head).unwrap();
    let e = render::decode(&cut).unwrap_err();
    println!("S02-A48 truncated ARW (4096 bytes): {}", e.code());
    // Recorded on the first run: rawler finds no decoder for 4096 bytes of a Sony file.
    assert_eq!(e.code(), "E_DECODE_UNSUPPORTED");
    let look = rawflow_core::presets::find("true-natural").unwrap();
    assert!(render::frame(&cut, &look, &EditDoc::default(), 1).is_err());
}

/// S11-A13 on real photos: three full-size ARW frames, `exact_math` on and off, at most 1/255.
#[test]
fn s11_a13_invisible_on_sample_arws() {
    let _g = lock();
    let Some(dir) = samples_or_skip() else { return };
    let files: Vec<PathBuf> = arws(&dir).into_iter().take(3).collect();
    if files.is_empty() {
        return common::skip("samples", "no ARW in RAWFLOW_SAMPLES; S11-A13");
    }
    let look = rawflow_core::presets::find("true-natural").unwrap();
    let mut worst = 0f32;
    for f in &files {
        render::set_exact_math(true);
        let (exact, _) = render::frame(f, &look, &EditDoc::default(), 7).unwrap();
        render::set_exact_math(false);
        let (fast, _) = render::frame(f, &look, &EditDoc::default(), 7).unwrap();
        assert_eq!((exact.w, exact.h), (fast.w, fast.h));
        let flat = |fr: &render::Frame32| fr.px.iter().flatten().copied().collect::<Vec<f32>>();
        let (a, b) = (flat(&exact), flat(&fast));
        let (w, h) = (exact.w as u32, exact.h as u32);
        common::invisible_check((w, h, &a), (w, h, &b))
            .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let m = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        println!(
            "S11-A13 {} {w}x{h}: max difference {:.3}/255 ({m:e})",
            f.display(),
            m * 255.0
        );
        worst = worst.max(m);
    }
    println!(
        "S11-A13 sample ARWs: max difference {:.3}/255",
        worst * 255.0
    );
}

/// Blueprint Phase 2: rawler decodes three or more makers. One line per file; a failing file is
/// printed, not unwrapped; the test fails only when fewer than three distinct extensions decode.
#[test]
fn makers_decode() {
    let _g = lock();
    let Some(dir) = std::env::var_os("RAWFLOW_SAMPLES_MAKERS")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    else {
        return common::skip("samples", "RAWFLOW_SAMPLES_MAKERS unset or not a folder");
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                && ["cr2", "nef", "orf", "rw2", "pef", "dng", "arw"].contains(&ext(p).as_str())
        })
        .collect();
    files.sort();
    let look = rawflow_core::presets::find("true-natural").unwrap();
    let mut decoded = std::collections::BTreeSet::new();
    for f in &files {
        let name = f
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let maker = name.split(['-', '.']).next().unwrap_or("?").to_string();
        let t = std::time::Instant::now();
        let (frame, _) = match render::frame(f, &look, &EditDoc::default(), 1) {
            Ok(r) => r,
            Err(e) => {
                println!("{maker} {name} FAIL {} {e}", e.code());
                continue;
            }
        };
        let ms = t.elapsed().as_millis();
        let n = (frame.w * frame.h) as f64;
        let mean: Vec<f64> = (0..3)
            .map(|c| frame.px.iter().map(|p| f64::from(p[c])).sum::<f64>() / n)
            .collect();
        let finite = frame.px.iter().flatten().all(|v| v.is_finite());
        let ok = !frame.px.is_empty() && finite && mean.iter().all(|m| (0.01..0.99).contains(m));
        println!(
            "{maker} {name} {} {} {} {:.4} {:.4} {:.4} {ms} {}",
            frame.w,
            frame.h,
            if finite { "finite" } else { "NOT-FINITE" },
            mean[0],
            mean[1],
            mean[2],
            if ok { "PASS" } else { "FAIL" }
        );
        if ok {
            decoded.insert(ext(f));
        }
    }
    assert!(
        decoded.len() >= 3,
        "only {} distinct extensions decode: {decoded:?}",
        decoded.len()
    );
}

// ---------- memory bounds: workloads to measure with `/usr/bin/time -l` (docs/spikes.md) ----------

/// Scroll an edited library: 16 threads ask for `Edited` thumbnails of every photo in the sample
/// folder, each with an edit, so every call runs the full render. Own data and cache dirs; the
/// sample folder is only read. Run in release with `--ignored`; it asserts only that thumbnails came.
#[test]
#[ignore = "memory workload; run by hand under /usr/bin/time -l"]
fn mem_thumbs_burst() {
    use rawflow_core::library::{ItemKey, Library, Origin, Query, ThumbKind};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let Some(dir) = samples_or_skip() else { return };
    let root = common::tmp_dir("mem-thumbs");
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let id = lib.add_folder(&dir).unwrap();
    let stop = AtomicBool::new(false);
    lib.scan(id, false, &|_| {}, &stop).unwrap();
    lib.hash_pending(usize::MAX, &[], &|_, _| {}, &|_| {}, &stop)
        .unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    let keys: Vec<ItemKey> = lib
        .query(&Query::default())
        .unwrap()
        .into_iter()
        .map(|i| i.key)
        .collect();
    for k in &keys {
        if let ItemKey::Hash(h) = k {
            lib.commit(h, &doc, Origin::Edit, None).unwrap();
        }
    }
    let next = AtomicUsize::new(0);
    let made = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| {
                while let Some(k) = keys.get(next.fetch_add(1, Ordering::SeqCst)) {
                    if lib.thumbnail(k, ThumbKind::Edited).is_ok() {
                        made.fetch_add(1, Ordering::SeqCst);
                    }
                }
            });
        }
    });
    println!(
        "mem_thumbs_burst: {} of {} thumbnails",
        made.load(Ordering::SeqCst),
        keys.len()
    );
    // an `Edited` thumbnail that fell back to `base` would measure the wrong path
    let k = keys.iter().find(|k| matches!(k, ItemKey::Hash(_))).unwrap();
    assert_ne!(
        lib.thumbnail(k, ThumbKind::Edited).unwrap(),
        lib.thumbnail(k, ThumbKind::Base).unwrap(),
        "the edited thumbnail is the base one"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Hold the arrow key through 20 photos: every switch opens the next RAW on one preview engine from
/// one of 8 threads (the app's command workers), draws a fit frame and closes the session it
/// replaces, as the edit view did. Run in release with `--ignored`.
#[test]
#[ignore = "memory workload; run by hand under /usr/bin/time -l"]
fn mem_preview_burst() {
    use rawflow_core::preview::{DocRequest, Engine, SessionId, View, Zoom};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let Some(dir) = samples_or_skip() else { return };
    let files: Vec<PathBuf> = arws(&dir).into_iter().take(20).collect();
    if files.is_empty() {
        return common::skip("samples", "no ARW in RAWFLOW_SAMPLES; mem_preview_burst");
    }
    let engine = Engine::new(true);
    let current: Mutex<Option<SessionId>> = Mutex::new(None);
    let next = AtomicUsize::new(0);
    let drawn = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(f) = files.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let Ok(sess) = engine.open(f) else {
                        continue;
                    };
                    let req = DocRequest {
                        request_id: 1,
                        doc: EditDoc::default(),
                        view: View {
                            zoom: Zoom::Fit,
                            center: (0.5, 0.5),
                            viewport: (2560, 1600),
                        },
                        before: false,
                        clip_highlights: false,
                        clip_shadows: false,
                        dragging: false,
                        uncropped: false,
                        show_mask: None,
                        show_tones: None,
                        tones_before_curve: false,
                    };
                    if engine.render_doc(sess, &req).is_ok() {
                        drawn.fetch_add(1, Ordering::SeqCst);
                    }
                    let prev = current
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .replace(sess);
                    if let Some(p) = prev {
                        engine.close(p);
                    }
                }
            });
        }
    });
    println!(
        "mem_preview_burst: {} of {} frames, {} decodes, backend {:?}",
        drawn.load(Ordering::SeqCst),
        files.len(),
        engine.stats().decodes,
        engine.backend()
    );
    assert!(drawn.load(Ordering::SeqCst) > 0);
}

/// S13-A20: the date that sorts a card into trips. The copy holds only the start of the file, so a date that needs
/// the rest of it fails here.
#[test]
fn s13_a20_the_start_of_a_file_gives_the_date_the_whole_file_gives() {
    let Some(dir) = common::samples_dir().unwrap() else {
        return common::skip("samples", "RAWFLOW_SAMPLES unset or not a folder");
    };
    let makers = std::env::var_os("RAWFLOW_SAMPLES_MAKERS").map(PathBuf::from);
    let tmp = common::tmp_dir("a20-head");
    let mut seen = 0;
    for f in [Some(dir), makers]
        .into_iter()
        .flatten()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            ["arw", "cr2", "nef", "orf", "rw2", "pef", "dng", "jpg"].contains(&ext(p).as_str())
        })
    {
        let Ok(want) = rawflow_core::exif::read(&f) else {
            continue;
        };
        let copy = tmp.join(f.file_name().unwrap());
        let bytes = std::fs::read(&f).unwrap();
        std::fs::write(&copy, &bytes[..bytes.len().min(128 * 1024)]).unwrap();
        let got = rawflow_core::exif::captured_at(&copy);
        assert_eq!(got, want.captured_at, "{}", f.display());
        seen += 1;
    }
    assert!(seen > 0, "no sample could be read");
}
