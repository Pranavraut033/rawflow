// SPDX-License-Identifier: GPL-3.0-or-later
//! The `mem.decode_held` and `mem.pool_load` failpoints (S11 §3.4). Run with
//! `--features failpoints -- --test-threads=1`.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::failpoint::{set, Action, Guard};
use rawflow_core::mem::{Class, DecodeGate};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

/// Hit once per real permit, while it is held; a nested acquire (release builds only; debug
/// builds assert on it) does not hit it.
#[test]
fn fp_mem_decode_held_counts_real_permits() {
    let _g = Guard::new();
    let hits = Arc::new(AtomicU64::new(0));
    set("mem.decode_held", Action::Count(hits.clone()));
    let gate = DecodeGate::new(1);
    {
        let _outer = gate.acquire(Class::Background);
        #[cfg(not(debug_assertions))]
        let _inner = gate.acquire(Class::Interactive);
    }
    let _again = gate.acquire(Class::Interactive);
    assert_eq!(hits.load(SeqCst), 2);
}

/// A panic at the point (permit held) still frees the slot.
#[test]
fn fp_mem_decode_held_panic_frees_the_permit() {
    let _g = Guard::new();
    set("mem.decode_held", Action::Panic);
    let gate = Arc::new(DecodeGate::new(1));
    let g = gate.clone();
    assert!(
        std::thread::spawn(move || drop(g.acquire(Class::Background)))
            .join()
            .is_err()
    );
    rawflow_core::failpoint::clear();
    let _p = gate.acquire(Class::Background);
    assert_eq!(gate.peak(), 1);
}

/// The app's Auto button twice: the scene and subject models load on the first call only, then
/// stay in the shared pools (they were reloaded on every click).
#[cfg(feature = "clip")]
#[test]
fn fp_mem_auto_one_twice_loads_models_once() {
    use rawflow_core::library::Library;
    let present = usize::from(rawflow_core::scene::model_present())
        + usize::from(rawflow_core::subject::model_present());
    if present == 0 {
        return common::skip("model", "no scene or subject model installed; pool reuse");
    }
    let _g = Guard::new();
    let loads = Arc::new(AtomicU64::new(0));
    set("mem.pool_load", Action::Count(loads.clone()));
    let dir = common::tmp_dir("fp-mem-auto");
    let lib = Library::open_in(&dir.join("data/library"), &dir.join("cache")).unwrap();
    let folder = dir.join("photos");
    std::fs::create_dir_all(&folder).unwrap();
    lib.add_folder(&folder).unwrap();
    let p = folder.join("a.jpg");
    image::RgbImage::from_pixel(8, 8, image::Rgb([90, 120, 150]))
        .save_with_format(&p, image::ImageFormat::Jpeg)
        .unwrap();
    let h = lib.ensure_hashed(&p).unwrap();
    // The JPEG is refused after the models are borrowed, which is all this test needs.
    let _ = rawflow_core::workflow::auto_one(&lib, &h);
    let first = loads.load(SeqCst);
    assert!((1..=present as u64).contains(&first), "{first}");
    let _ = rawflow_core::workflow::auto_one(&lib, &h);
    assert_eq!(loads.load(SeqCst), first, "the second Auto loads nothing");
}

/// A load that panics at the point frees its slot: the next borrow loads again.
#[test]
fn fp_mem_pool_load_panic_frees_the_slot() {
    let _g = Guard::new();
    set("mem.pool_load", Action::Panic);
    let pool = Arc::new(rawflow_core::mem::Pool::<u8>::new(1));
    let p = pool.clone();
    assert!(std::thread::spawn(move || drop(p.get(|| Ok::<_, ()>(1))))
        .join()
        .is_err());
    rawflow_core::failpoint::clear();
    assert_eq!(pool.loaded(), 0);
    assert_eq!(*pool.get(|| Ok::<_, ()>(2)).unwrap(), 2);
}

/// S08 item 18: cull's RAW read takes a decode permit (here on a file it then fails to read).
#[test]
fn cull_read_raw_takes_a_permit() {
    let _g = Guard::new();
    let hits = Arc::new(AtomicU64::new(0));
    {
        let hits = hits.clone();
        set(
            "mem.decode_held",
            Action::Call(Box::new(move || {
                hits.fetch_add(1, SeqCst);
            })),
        );
    }
    let junk = common::tmp_dir("read-raw").join("x.ARW");
    std::fs::write(&junk, b"not a raw").unwrap();
    assert!(rawflow_core::cull::read_raw(&junk).is_err());
    assert_eq!(hits.load(SeqCst), 1);
}
