// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-up of a test's temp folder. Alone in its file, so that the other crates' tests include it by path.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

struct Dirs(RefCell<Vec<PathBuf>>);

impl Drop for Dirs {
    fn drop(&mut self) {
        for dir in self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Removes `dir` when the calling test ends, also when it fails: every test has a thread of its own, and its locals go
/// first. Not for a folder several tests share. A test process that is killed leaves its folder behind.
pub fn remove_at_end(dir: &Path) {
    thread_local!(static DIRS: Dirs = const { Dirs(RefCell::new(Vec::new())) });
    DIRS.with(|d| d.0.borrow_mut().push(dir.to_path_buf()));
}
