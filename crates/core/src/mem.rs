// SPDX-License-Identifier: GPL-3.0-or-later
//! Memory limits sized from the Mac's physical RAM, and the decode gate that caps how many
//! full-resolution decodes exist at once.
//!
//! [`limits_for`] is pure: RAM in, counts and budgets out. [`limits`] applies it to the RAM read
//! once per process ([`physical_ram`]). RAM changes counts and budgets only, never pixels.
//!
//! [`DecodeGate`] is a counting semaphore with two classes. Background work (export, thumbnails,
//! cull) shares `background` permits; one more permit is kept for interactive work (opening a
//! photo in the editor), so a saturated export never blocks the photo the user is looking at.
//! A [`Permit`] gives its slot back on drop, also when the holder panics.
//!
//! [`Pool`] shares loaded ONNX models across threads: `SUBJECT` (2), `SCENE` (1),
//! `DETECTORS` (2) and `EXPOSURE_FACES` (1) hold at most that many sessions each for the life of the process, where
//! there was one per worker thread or one per run.
//!
//! Lock order: decode permit, then model pool, then preview `held`, then `levels`. Nothing that
//! holds a model waits for a permit.
//!
//! No gated path calls another gated path. A thread asking for a second permit while it holds
//! one is a bug: debug builds assert on it, and release builds hand back a permit that frees
//! nothing, so the mistake cannot deadlock on the thread's own slot.
//!
//! Fan-out: the held flag is per thread, so workers never see a permit their parent holds. A
//! thread that holds a permit must not wait on workers that acquire one: with every slot taken
//! by such parents the workers never enter and nothing finishes. Work that fans out takes the
//! permit inside each worker, never around the whole batch.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};

const GIB: u64 = 1 << 30;
/// Used when the RAM size cannot be read.
const FALLBACK_RAM: u64 = 16 * GIB;

/// Counts and budgets for one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Decode permits shared by background work; one more is reserved for interactive work.
    pub background: usize,
    /// Bytes of decoded images and levels the preview engine may hold.
    pub preview_budget: u64,
    /// Largest image, in pixels, the GPU preview path takes.
    pub gpu_max_px: u64,
}

/// The limits for a machine with `ram` bytes of physical memory.
///
/// | Limit | Formula |
/// |---|---|
/// | background permits | `clamp(ram / 4 GiB, 1, 8)` |
/// | preview budget | `clamp(ram · 3/32, 1 GiB, 4 GiB)` (16 GiB gives 1.5 GiB) |
/// | GPU cap | `clamp(ram / 256, 16 Mi, 64 Mi)` pixels (16 GiB keeps today's 64 Mi) |
pub fn limits_for(ram: u64) -> Limits {
    Limits {
        background: (ram / (4 * GIB)).clamp(1, 8) as usize,
        preview_budget: (ram.saturating_mul(3) / 32).clamp(GIB, 4 * GIB),
        gpu_max_px: (ram / 256).clamp(16 << 20, 64 << 20),
    }
}

/// [`limits_for`] this machine's RAM.
pub fn limits() -> Limits {
    limits_for(physical_ram())
}

/// Physical RAM in bytes, read once: `sysctl -n hw.memsize` on macOS, `MemTotal` from
/// `/proc/meminfo` on Linux, 16 GiB when neither answers.
pub fn physical_ram() -> u64 {
    static RAM: OnceLock<u64> = OnceLock::new();
    *RAM.get_or_init(|| {
        let sysctl = std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_sysctl(&String::from_utf8_lossy(&o.stdout)));
        sysctl
            .or_else(|| {
                std::fs::read_to_string("/proc/meminfo")
                    .ok()
                    .and_then(|s| parse_meminfo(&s))
            })
            .unwrap_or(FALLBACK_RAM)
    })
}

/// `sysctl -n hw.memsize` output: bytes as one decimal number.
fn parse_sysctl(out: &str) -> Option<u64> {
    out.trim().parse().ok().filter(|&n| n > 0)
}

/// The `MemTotal:  N kB` line of `/proc/meminfo`.
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let mut parts = line.split_whitespace().skip(1);
    let kib: u64 = parts.next()?.parse().ok()?;
    if parts.next() != Some("kB") || kib == 0 {
        return None;
    }
    kib.checked_mul(1024)
}

/// Who asks for a decode permit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The photo the user is looking at; may use the reserved permit.
    Interactive,
    /// Export, thumbnails, cull; never takes the reserved permit.
    Background,
}

struct State {
    /// Permits held now.
    held: usize,
    /// Most permits held at once since the gate was made or resized.
    peak: usize,
    /// Background work waits while `held >= background`.
    background: usize,
    /// Interactive work waits while `held >= total`.
    total: usize,
}

/// A counting semaphore over full-resolution decodes (see the module docs).
pub struct DecodeGate {
    state: Mutex<State>,
    freed: Condvar,
}

thread_local! {
    /// Address of the gate this thread holds a real permit from; 0 when it holds none.
    static HOLDING: Cell<usize> = const { Cell::new(0) };
}

/// One decode permit; frees its slot on drop. Not `Send`: it must drop on the thread that took
/// it, which owns the nested-acquire flag.
#[must_use = "the permit is freed as soon as it is dropped"]
pub struct Permit<'a> {
    /// `None` for a nested permit, which frees nothing.
    gate: Option<&'a DecodeGate>,
    _not_send: PhantomData<*const ()>,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if let Some(gate) = self.gate {
            debug_assert_eq!(HOLDING.get(), gate.addr(), "a real permit drops unflagged");
            HOLDING.set(0);
            let mut s = gate.lock();
            s.held = s.held.saturating_sub(1);
            drop(s);
            // Both classes wait on one condvar; wake all so an interactive waiter is not
            // starved by a background one that still cannot enter.
            gate.freed.notify_all();
        }
    }
}

impl DecodeGate {
    /// A gate with `background` background permits plus one reserved for interactive work.
    pub fn new(background: usize) -> Self {
        let background = background.max(1);
        Self {
            state: Mutex::new(State {
                held: 0,
                peak: 0,
                background,
                total: background + 1,
            }),
            freed: Condvar::new(),
        }
    }

    fn addr(&self) -> usize {
        std::ptr::from_ref(self) as usize
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Wait for a permit of `class`. A thread that already holds a permit must not ask again
    /// (see the module docs): debug builds panic, release builds return at once with a permit
    /// that frees nothing.
    pub fn acquire(&self, class: Class) -> Permit<'_> {
        let held = HOLDING.get();
        if held != 0 {
            debug_assert!(
                held != self.addr(),
                "nested decode permit: a gated path called another gated path"
            );
            debug_assert!(
                held == self.addr(),
                "decode permit taken on a second gate while holding one"
            );
            return Permit {
                gate: None,
                _not_send: PhantomData,
            };
        }
        let mut s = self.lock();
        loop {
            let cap = match class {
                Class::Interactive => s.total,
                Class::Background => s.background,
            };
            if s.held < cap {
                break;
            }
            s = self.freed.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        s.held += 1;
        s.peak = s.peak.max(s.held);
        drop(s);
        HOLDING.set(self.addr());
        let permit = Permit {
            gate: Some(self),
            _not_send: PhantomData,
        };
        // After the permit exists, so a Panic action frees the slot through `Drop`.
        crate::failpoint!("mem.decode_held");
        permit
    }

    /// Most permits held at once since the gate was made or last resized.
    pub fn peak(&self) -> usize {
        self.lock().peak
    }

    /// Resize to `total` permits in all, the reserved interactive one included: `total − 1`
    /// background and one reserved. `total` 1 means one permit shared by both classes (no
    /// reservation); `total` 0 panics. Resets [`peak`](Self::peak) to the permits held now, so
    /// right after a shrink it can read above the new cap until those drop. Permits already
    /// held stay valid; new ones wait until `held` is under the new cap.
    pub fn set_permits(&self, total: usize) {
        assert!(total >= 1, "a decode gate needs at least one permit");
        let mut s = self.lock();
        s.total = total;
        s.background = (total - 1).max(1);
        s.peak = s.held;
        drop(s);
        self.freed.notify_all();
    }
}

/// The process-wide gate, sized by [`limits`].
pub fn gate() -> &'static DecodeGate {
    static GATE: OnceLock<DecodeGate> = OnceLock::new();
    GATE.get_or_init(|| DecodeGate::new(limits().background))
}

/// [`DecodeGate::acquire`] on the process-wide gate.
pub fn acquire(class: Class) -> Permit<'static> {
    gate().acquire(class)
}

/// Test hook: resize the process-wide gate to `total` permits in all, the reserved interactive
/// one included (see [`DecodeGate::set_permits`]).
pub fn set_decode_permits(total: usize) {
    gate().set_permits(total);
}

/// A small pool of loaded models (ONNX sessions) shared by every thread: at most `cap` exist,
/// each made on first need and kept for the process. [`get`](Self::get) hands out an idle one,
/// loads a new one while under the cap (outside the lock, so a slow load blocks no other
/// borrower) or waits for one to come back. A failed load is not kept and frees its slot. A
/// [`Lease`] gives its model back on drop, also when the borrower panics.
///
/// Lock order: a thread takes its decode permit before it borrows a model, and never waits for
/// a permit while it holds one.
pub struct Pool<T> {
    cap: usize,
    state: Mutex<PoolState<T>>,
    back: Condvar,
}

struct PoolState<T> {
    idle: Vec<T>,
    /// Models that exist or are being loaded.
    live: usize,
    /// Most models lent at once.
    peak_lent: usize,
    lent: usize,
}

/// A model borrowed from a [`Pool`]; returned on drop.
pub struct Lease<'a, T> {
    pool: &'a Pool<T>,
    item: Option<T>,
}

impl<T> std::ops::Deref for Lease<'_, T> {
    type Target = T;
    // proven: `item` is `Some` from construction until `drop`.
    #[allow(clippy::expect_used)]
    fn deref(&self) -> &T {
        self.item
            .as_ref()
            .expect("a lease holds its model until dropped")
    }
}

impl<T> std::ops::DerefMut for Lease<'_, T> {
    // proven: as for `deref`.
    #[allow(clippy::expect_used)]
    fn deref_mut(&mut self) -> &mut T {
        self.item
            .as_mut()
            .expect("a lease holds its model until dropped")
    }
}

impl<T> Drop for Lease<'_, T> {
    fn drop(&mut self) {
        let mut s = self.pool.lock();
        s.lent = s.lent.saturating_sub(1);
        if let Some(t) = self.item.take() {
            s.idle.push(t);
        }
        drop(s);
        self.pool.back.notify_one();
    }
}

/// Frees a loading slot unless the load succeeded (a failed or panicking load).
struct Loading<'a, T> {
    pool: &'a Pool<T>,
    done: bool,
}

impl<T> Drop for Loading<'_, T> {
    fn drop(&mut self) {
        if !self.done {
            let mut s = self.pool.lock();
            s.live = s.live.saturating_sub(1);
            s.lent = s.lent.saturating_sub(1);
            drop(s);
            self.pool.back.notify_one();
        }
    }
}

impl<T> Pool<T> {
    /// A pool of at most `cap` models (at least 1).
    pub const fn new(cap: usize) -> Self {
        Self {
            cap: if cap == 0 { 1 } else { cap },
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                live: 0,
                peak_lent: 0,
                lent: 0,
            }),
            back: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, PoolState<T>> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Borrow a model, loading one with `load` when none is idle and the pool is under its cap,
    /// else wait for one to come back.
    pub fn get<E>(&self, load: impl FnOnce() -> Result<T, E>) -> Result<Lease<'_, T>, E> {
        let mut s = self.lock();
        loop {
            if let Some(t) = s.idle.pop() {
                s.lent += 1;
                s.peak_lent = s.peak_lent.max(s.lent);
                return Ok(Lease {
                    pool: self,
                    item: Some(t),
                });
            }
            if s.live < self.cap {
                break;
            }
            s = self.back.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        s.live += 1;
        s.lent += 1;
        s.peak_lent = s.peak_lent.max(s.lent);
        drop(s);
        let mut slot = Loading {
            pool: self,
            done: false,
        };
        crate::failpoint!("mem.pool_load");
        let t = load()?;
        slot.done = true;
        Ok(Lease {
            pool: self,
            item: Some(t),
        })
    }

    /// Models loaded and kept (idle or lent).
    pub fn loaded(&self) -> usize {
        self.lock().live
    }

    /// Most models lent at once.
    pub fn peak(&self) -> usize {
        self.lock().peak_lent
    }
}

/// U-2-Net person masks (render's subject lift and `look auto`).
#[cfg(feature = "clip")]
pub static SUBJECT: Pool<crate::subject::SubjectModel> = Pool::new(2);
/// CLIP scene scores (`look auto`).
#[cfg(feature = "clip")]
pub static SCENE: Pool<crate::scene::SceneModel> = Pool::new(1);
/// Face, eye and animal detectors (cull).
#[cfg(feature = "clip")]
pub static DETECTORS: Pool<crate::faces::Detectors> = Pool::new(2);
/// Faces for the automatic exposure (export and preview): its own, so that the photo being opened never queues behind a cull.
#[cfg(feature = "clip")]
pub static EXPOSURE_FACES: Pool<crate::faces::Detectors> = Pool::new(1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sysctl_and_meminfo() {
        assert_eq!(parse_sysctl("17179869184\n"), Some(16 * GIB));
        assert_eq!(parse_sysctl("0\n"), None);
        assert_eq!(parse_sysctl("hw.memsize: 1\n"), None);
        let meminfo = "MemTotal:       16384000 kB\nMemFree:  1 kB\n";
        assert_eq!(parse_meminfo(meminfo), Some(16_384_000 * 1024));
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
        assert_eq!(parse_meminfo("MemTotal: 12 MB\n"), None);
    }
}
