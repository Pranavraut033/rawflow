// SPDX-License-Identifier: GPL-3.0-or-later
//! S11-A2 to A8: the failpoint mechanisms (S11 §2.2–2.3). Run with
//! `--features failpoints -- --test-threads=1`; every test holds `failpoint::Guard`.
#![cfg(feature = "failpoints")]

mod common;

use common::{kill_child, kill_rerun};
use rawflow_core::failpoint::{set, Action, Guard};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Barrier};

/// The probe of S11-A2: two points, `probe.a` before `probe.b`.
fn probe() -> Result<(), String> {
    rawflow_core::failpoint!("probe.a", "a failed".to_string());
    rawflow_core::failpoint!("probe.b", "b failed".to_string());
    Ok(())
}

/// Run test `name` of this binary as a child with the given `RAWFLOW_FAILPOINTS`.
fn child(name: &str, failpoints: &str) -> bool {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--test-threads=1"])
        .env("RAWFLOW_FAILPOINTS", failpoints)
        .env_remove("RAWFLOW_KILL_CHILD")
        .output()
        .unwrap()
        .status
        .success()
}

fn touch(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), b"").unwrap();
}

fn files(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn s11_a2_empty_env_probe_ok() {
    let _g = Guard::new();
    assert_eq!(probe(), Ok(()));
}

#[test]
fn s11_a2_no_action() {
    let _g = Guard::new();
    assert_eq!(probe(), Ok(()));
    // Unset is the normal run; empty, and anything but `abort`, changes nothing.
    assert!(child("s11_a2_empty_env_probe_ok", ""));
    assert!(child(
        "s11_a2_empty_env_probe_ok",
        "probe.a=error,probe.b=panic,probe.a"
    ));
}

#[test]
fn s11_a3_error_and_panic() {
    let _g = Guard::new();
    set("probe.a", Action::Error);
    assert_eq!(probe(), Err("a failed".into()));
    rawflow_core::failpoint::clear();
    // probe.b alone: probe.a is not affected (it passes), probe.b returns its error.
    set("probe.b", Action::Error);
    assert_eq!(probe(), Err("b failed".into()));
    rawflow_core::failpoint::clear();

    let msg = |r: std::thread::Result<Result<(), String>>| {
        let e = r.expect_err("probe should panic");
        e.downcast_ref::<String>().cloned().unwrap_or_default()
    };
    set("probe.a", Action::Panic);
    assert!(msg(std::panic::catch_unwind(probe)).contains("probe.a"));
    rawflow_core::failpoint::clear();
    set("probe.b", Action::Panic);
    let m = msg(std::panic::catch_unwind(probe));
    assert!(m.contains("probe.b") && !m.contains("probe.a"), "{m}");
}

#[test]
fn s11_a4_call_and_count() {
    let _g = Guard::new();
    let flag = Arc::new(AtomicBool::new(false));
    let runs = Arc::new(AtomicU64::new(0));
    let (f, r) = (flag.clone(), runs.clone());
    set(
        "probe.a",
        Action::Call(Box::new(move || {
            f.store(true, SeqCst);
            r.fetch_add(1, SeqCst);
        })),
    );
    assert!(!flag.load(SeqCst));
    for _ in 0..3 {
        assert_eq!(probe(), Ok(()));
    }
    assert!(flag.load(SeqCst));
    assert_eq!(runs.load(SeqCst), 3);

    let n = Arc::new(AtomicU64::new(0));
    set("probe.a", Action::Count(n.clone()));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..250 {
                    assert_eq!(probe(), Ok(()));
                }
            });
        }
    });
    assert_eq!(n.load(SeqCst), 1000);
}

#[test]
fn s11_a5_kill_rerun() {
    let _g = Guard::new();
    if let Some(dir) = kill_child() {
        touch(&dir, "before");
        let _ = probe();
        touch(&dir, "after");
        return;
    }
    let dir = kill_rerun("s11_a5_kill_rerun", "probe.a");
    assert!(dir.join("before").exists());
    assert!(!dir.join("after").exists());
    // Without the variable the same child code completes.
    let dir2 = common::tmp_dir("a5-rerun");
    let ok = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "s11_a5_kill_rerun", "--test-threads=1"])
        .env("RAWFLOW_KILL_CHILD", &dir2)
        .env_remove("RAWFLOW_FAILPOINTS")
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok && dir2.join("before").exists() && dir2.join("after").exists());
}

#[test]
fn s11_a6_abort_on_third_hit() {
    let _g = Guard::new();
    if let Some(dir) = kill_child() {
        for i in 1..=5 {
            let _ = probe();
            touch(&dir, &format!("pass-{i}"));
        }
        return;
    }
    let dir = kill_rerun("s11_a6_abort_on_third_hit", "probe.a@3");
    assert!(dir.join("pass-1").exists() && dir.join("pass-2").exists());
    assert_eq!(files(&dir), 2);
}

#[test]
fn s11_a7_counted_abort_holds_the_lock() {
    let _g = Guard::new();
    if let Some(dir) = kill_child() {
        // Rounds of 4 hits; the barrier makes the 4 files of round 1 certain before round 2's
        // first hit (the 5th) aborts. The other 3 threads must not pass that point after it.
        let barrier = Barrier::new(4);
        std::thread::scope(|s| {
            for t in 0..4 {
                let (dir, barrier) = (&dir, &barrier);
                s.spawn(move || {
                    for pass in 0..10 {
                        let _ = probe();
                        touch(dir, &format!("t{t}-p{pass}"));
                        barrier.wait();
                    }
                });
            }
        });
        return;
    }
    for _ in 0..20 {
        let dir = kill_rerun("s11_a7_counted_abort_holds_the_lock", "probe.a@5");
        assert_eq!(files(&dir), 4);
        // Files are written after the probe: none from round 2 means no thread passed after the
        // aborting 5th hit.
        for e in std::fs::read_dir(&dir).unwrap() {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            assert!(n.ends_with("-p0"), "a thread passed after the abort: {n}");
        }
    }
}

#[test]
fn s11_a8_guard_serialises_and_clears() {
    static HOLDERS: AtomicU64 = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                for _ in 0..20 {
                    let _g = Guard::new();
                    assert_eq!(HOLDERS.fetch_add(1, SeqCst), 0);
                    set("probe.a", Action::Error);
                    std::thread::yield_now();
                    HOLDERS.fetch_sub(1, SeqCst);
                }
            });
        }
    });
    // A panicking test: the guard still clears, and the next one takes it with no poison error.
    let r = std::panic::catch_unwind(|| {
        let _g = Guard::new();
        set("probe.a", Action::Error);
        panic!("test failed while holding the guard");
    });
    assert!(r.is_err());
    // Checked BEFORE any new guard (`Guard::new` clears by itself, which would hide a Drop that
    // does not): `hit` is true while `Action::Error` is still set, so it fails if Drop skips
    // `clear()`. Needs `--test-threads=1` (no other test sets an action meanwhile).
    assert!(!rawflow_core::failpoint::hit("probe.a"));
    assert_eq!(probe(), Ok(()));
    // The next test takes the (poisoned) guard without a poison error.
    let _g = Guard::new();
}
