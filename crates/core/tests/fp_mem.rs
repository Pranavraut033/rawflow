// SPDX-License-Identifier: GPL-3.0-or-later
//! The `mem.decode_held` failpoint (S11 §3.4). Run with `--features failpoints -- --test-threads=1`.
#![cfg(feature = "failpoints")]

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
