// SPDX-License-Identifier: GPL-3.0-or-later
//! RAM-sized limits and the decode gate (`mem`). Every test uses its own `DecodeGate`, never
//! the process-wide one, so tests running in parallel do not share permits.

use rawflow_core::mem::{limits_for, Class, DecodeGate, Limits, Pool};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

const GIB: u64 = 1 << 30;
const MPX: u64 = 1 << 20;

#[test]
fn limits_table() {
    let row = |background, budget_mib: u64, gpu_mpx: u64| Limits {
        background,
        preview_budget: budget_mib << 20,
        gpu_max_px: gpu_mpx * MPX,
    };
    assert_eq!(limits_for(4 * GIB), row(1, 1024, 16));
    assert_eq!(limits_for(8 * GIB), row(2, 1024, 32));
    // 16 GiB keeps today's preview budget (1.5 GiB) and GPU cap (preview.rs `GPU_MAX_PX`).
    assert_eq!(limits_for(16 * GIB), row(4, 1536, 64));
    assert_eq!(limits_for(32 * GIB), row(8, 3072, 64));
    assert_eq!(limits_for(64 * GIB), row(8, 4096, 64));
    // Out of range either way still clamps.
    assert_eq!(limits_for(0), row(1, 1024, 16));
    assert_eq!(limits_for(u64::MAX), row(8, 4096, 64));
}

/// 16 threads hammer a gate; the number holding a permit at once never exceeds the cap. Then
/// `cap` threads take a permit each and wait for one another, so the cap is reached without
/// relying on the hammer's timing.
fn hammer(gate: Arc<DecodeGate>, class: Class, cap: usize) {
    let now = Arc::new(AtomicUsize::new(0));
    let max = Arc::new(AtomicUsize::new(0));
    let start = Arc::new(Barrier::new(16));
    let threads: Vec<_> = (0..16)
        .map(|_| {
            let (gate, now, max, start) = (gate.clone(), now.clone(), max.clone(), start.clone());
            thread::spawn(move || {
                start.wait();
                for _ in 0..4 {
                    let _p = gate.acquire(class);
                    let n = now.fetch_add(1, SeqCst) + 1;
                    max.fetch_max(n, SeqCst);
                    thread::sleep(Duration::from_millis(2));
                    now.fetch_sub(1, SeqCst);
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert!(max.load(SeqCst) <= cap, "seen {} > {cap}", max.load(SeqCst));
    assert!(gate.peak() <= cap, "peak {} > {cap}", gate.peak());
    let all_hold = Arc::new(Barrier::new(cap));
    let fill: Vec<_> = (0..cap)
        .map(|_| {
            let (gate, all_hold) = (gate.clone(), all_hold.clone());
            thread::spawn(move || {
                let _p = gate.acquire(class);
                all_hold.wait();
            })
        })
        .collect();
    for t in fill {
        t.join().unwrap();
    }
    assert_eq!(gate.peak(), cap);
}

#[test]
fn peak_within_permits_under_16_threads() {
    hammer(Arc::new(DecodeGate::new(3)), Class::Background, 3);
    hammer(Arc::new(DecodeGate::new(3)), Class::Interactive, 4);
    let resized = Arc::new(DecodeGate::new(8));
    resized.set_permits(2);
    hammer(resized.clone(), Class::Background, 1);
    resized.set_permits(2);
    hammer(resized, Class::Interactive, 2);
}

#[test]
fn interactive_gets_permit_when_background_saturated() {
    let gate = Arc::new(DecodeGate::new(2));
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
    let holders: Vec<_> = (0..2)
        .map(|_| {
            let (gate, held_tx, release_rx) = (gate.clone(), held_tx.clone(), release_rx.clone());
            thread::spawn(move || {
                let _p = gate.acquire(Class::Background);
                held_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
            })
        })
        .collect();
    held_rx.recv().unwrap();
    held_rx.recv().unwrap();

    // A third background request waits...
    let (bg_tx, bg_rx) = mpsc::channel();
    let waiter = {
        let gate = gate.clone();
        thread::spawn(move || {
            let _p = gate.acquire(Class::Background);
            bg_tx.send(()).unwrap();
        })
    };
    assert!(bg_rx.recv_timeout(Duration::from_millis(100)).is_err());

    // ...while an interactive one gets the reserved permit at once.
    let (fg_tx, fg_rx) = mpsc::channel();
    let fg = {
        let gate = gate.clone();
        thread::spawn(move || {
            let _p = gate.acquire(Class::Interactive);
            fg_tx.send(()).unwrap();
        })
    };
    fg_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    fg.join().unwrap();
    assert_eq!(gate.peak(), 3);

    release_tx.send(()).unwrap();
    release_tx.send(()).unwrap();
    for h in holders {
        h.join().unwrap();
    }
    bg_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    waiter.join().unwrap();
}

/// A nested acquire is a bug that debug builds assert on.
#[test]
#[cfg(debug_assertions)]
fn nested_acquire_panics_in_debug() {
    let gate = DecodeGate::new(2);
    let _outer = gate.acquire(Class::Background);
    let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drop(gate.acquire(Class::Interactive));
    }));
    assert!(nested.is_err());
    // So does a permit on a second gate while one is held.
    let other = DecodeGate::new(2);
    let second = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drop(other.acquire(Class::Background));
    }));
    assert!(second.is_err());
    assert_eq!(gate.peak(), 1);
    assert_eq!(other.peak(), 0);
}

/// In release builds the same mistake gets a permit that frees nothing instead of deadlocking.
#[test]
#[cfg(not(debug_assertions))]
fn nested_acquire_on_one_thread_is_a_no_op() {
    let gate = DecodeGate::new(1);
    let outer = gate.acquire(Class::Background);
    // Background is full (1 of 1); a nested request would deadlock if it took a slot.
    let inner = gate.acquire(Class::Background);
    let inner2 = gate.acquire(Class::Interactive);
    drop(inner2);
    drop(inner);
    assert_eq!(gate.peak(), 1);
    // The nested drops freed nothing: another thread still finds background full.
    let (tx, rx) = mpsc::channel();
    thread::scope(|s| {
        s.spawn(|| {
            let _p = gate.acquire(Class::Background);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(outer);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    // And this thread takes a real permit again after the outer one is gone.
    let _again = gate.acquire(Class::Background);
}

/// The held flag is per thread: a worker spawned by a permit holder takes its own slot, so a
/// holder that waits on such a worker blocks it until the holder lets go. Fan-out must take
/// permits inside the workers (module docs).
#[test]
fn fan_out_under_a_held_permit_waits_for_the_parent() {
    let gate = DecodeGate::new(1);
    let parent = gate.acquire(Class::Background);
    let (tx, rx) = mpsc::channel();
    thread::scope(|s| {
        s.spawn(|| {
            let _p = gate.acquire(Class::Background);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(parent);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    assert_eq!(gate.peak(), 1);
}

#[test]
fn permit_released_on_panic() {
    let gate = Arc::new(DecodeGate::new(1));
    let g = gate.clone();
    let r = thread::spawn(move || {
        let _p = g.acquire(Class::Background);
        panic!("decode failed");
    })
    .join();
    assert!(r.is_err());
    // The single background slot is free again.
    let (tx, rx) = mpsc::channel();
    let g = gate.clone();
    thread::spawn(move || {
        let _p = g.acquire(Class::Background);
        tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
}

#[test]
fn physical_ram_is_plausible() {
    let ram = rawflow_core::mem::physical_ram();
    assert!(ram >= GIB, "{ram}");
    assert_eq!(rawflow_core::mem::physical_ram(), ram);
}

/// 16 threads borrowing from a pool of 2: never more than 2 lent or loaded, and loads stop once
/// the pool is full.
#[test]
fn pool_cap_is_respected() {
    let pool: Pool<usize> = Pool::new(2);
    let loads = AtomicUsize::new(0);
    let lent = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| {
                for _ in 0..20 {
                    let _m = pool
                        .get(|| Ok::<_, ()>(loads.fetch_add(1, SeqCst)))
                        .unwrap();
                    let now = lent.fetch_add(1, SeqCst) + 1;
                    most.fetch_max(now, SeqCst);
                    thread::yield_now();
                    lent.fetch_sub(1, SeqCst);
                }
            });
        }
    });
    assert!(most.load(SeqCst) <= 2, "{}", most.load(SeqCst));
    assert!(pool.peak() <= 2 && pool.loaded() <= 2);
    assert_eq!(loads.load(SeqCst), pool.loaded());
}

/// A borrower that panics gives the model back; the next borrow reuses it, no second load.
#[test]
fn pool_panic_returns_the_model() {
    let pool: Arc<Pool<u32>> = Arc::new(Pool::new(1));
    let p = pool.clone();
    let r = thread::spawn(move || {
        let _m = p.get(|| Ok::<_, ()>(7)).unwrap();
        panic!("inference failed");
    })
    .join();
    assert!(r.is_err());
    let m = pool
        .get(|| -> Result<u32, ()> { panic!("must reuse the model") })
        .unwrap();
    assert_eq!(*m, 7);
    assert_eq!(pool.loaded(), 1);
}

/// A failed load is not kept and frees its slot: the next borrow loads again.
#[test]
fn pool_failed_load_is_not_cached() {
    let pool: Pool<u32> = Pool::new(1);
    assert!(pool.get(|| Err::<u32, _>("missing")).is_err());
    assert_eq!(pool.loaded(), 0);
    assert_eq!(*pool.get(|| Ok::<_, ()>(3)).unwrap(), 3);
    // A panicking load frees its slot too.
    let pool: Arc<Pool<u32>> = Arc::new(Pool::new(1));
    let p = pool.clone();
    assert!(
        thread::spawn(move || drop(p.get(|| -> Result<u32, ()> { panic!("load") })))
            .join()
            .is_err()
    );
    assert_eq!(pool.loaded(), 0);
    assert_eq!(*pool.get(|| Ok::<_, ()>(4)).unwrap(), 4);
}
