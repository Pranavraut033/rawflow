// SPDX-License-Identifier: GPL-3.0-or-later
//! Test-only failpoints (S11 §2.2–2.3, registry §3.4). Without the `failpoints` feature the
//! macro expands to nothing, so release builds carry no failpoint name or code.
//!
//! - `failpoint!("name")`: Panic, Call, Count, or an environment abort at that point.
//! - `failpoint!("name", err)`: as above, and with `Action::Error` set the enclosing function
//!   returns `Err(err.into())` (the owning sheet's I/O error).
//!
//! Tests set actions in process with [`set`] while holding a [`Guard`]. The environment
//! (`RAWFLOW_FAILPOINTS=a=abort,b=abort@3`) is read once and only for `abort`.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// What a failpoint does when hit.
pub enum Action {
    /// The call returns its sheet's error (only at a `failpoint!(name, err)` site).
    Error,
    /// Panic at the point.
    Panic,
    /// Run the closure once per hit.
    Call(Box<dyn Fn() + Send + Sync>),
    /// Add 1 per hit.
    Count(Arc<AtomicU64>),
}

#[derive(Clone)]
enum Act {
    Error,
    Panic,
    Call(Arc<dyn Fn() + Send + Sync>),
    Count(Arc<AtomicU64>),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn actions() -> &'static Mutex<HashMap<String, Act>> {
    static A: OnceLock<Mutex<HashMap<String, Act>>> = OnceLock::new();
    A.get_or_init(Default::default)
}

/// `name → (abort on this hit, hits so far)`, from `RAWFLOW_FAILPOINTS`.
fn aborts() -> &'static Mutex<HashMap<String, (u64, u64)>> {
    static E: OnceLock<Mutex<HashMap<String, (u64, u64)>>> = OnceLock::new();
    E.get_or_init(|| {
        let spec = std::env::var("RAWFLOW_FAILPOINTS").unwrap_or_default();
        let map = spec
            .split(',')
            .filter_map(|item| {
                let (name, act) = item.trim().split_once('=')?;
                let n = match act.strip_prefix("abort") {
                    Some("") => 1,
                    Some(rest) => rest.strip_prefix('@')?.parse().ok().filter(|&n| n >= 1)?,
                    None => return None,
                };
                Some((name.to_string(), (n, 0)))
            })
            .collect();
        Mutex::new(map)
    })
}

/// Set the action for `name` (replaces any earlier one).
pub fn set(name: &str, action: Action) {
    let a = match action {
        Action::Error => Act::Error,
        Action::Panic => Act::Panic,
        Action::Call(f) => Act::Call(Arc::from(f)),
        Action::Count(c) => Act::Count(c),
    };
    lock(actions()).insert(name.to_string(), a);
}

/// Remove every action set in process.
pub fn clear() {
    lock(actions()).clear();
}

/// Process-wide lock for tests that set actions; clears every action on drop, also when the
/// test panics, and never reports poison.
pub struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Guard {
    pub fn new() -> Self {
        static G: Mutex<()> = Mutex::new(());
        let g = lock(&G);
        clear();
        Guard(g)
    }
}

impl Default for Guard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        clear();
    }
}

/// Called by the macro. Returns true when `Action::Error` is set for `name`.
#[doc(hidden)]
pub fn hit(name: &str) -> bool {
    {
        // Every hit of an abort point takes this lock first; the Nth hit aborts while holding it,
        // so no other thread passes the point after the Nth hit (S11 §2.3).
        let mut env = lock(aborts());
        if let Some((at, n)) = env.get_mut(name) {
            *n += 1;
            if *n == *at {
                std::process::abort();
            }
        }
    }
    let act = lock(actions()).get(name).cloned();
    match act {
        None => false,
        Some(Act::Error) => true,
        Some(Act::Panic) => panic!("failpoint {name}"),
        Some(Act::Call(f)) => {
            f();
            false
        }
        Some(Act::Count(c)) => {
            c.fetch_add(1, Ordering::SeqCst);
            false
        }
    }
}
