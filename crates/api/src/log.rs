// SPDX-License-Identifier: GPL-3.0-or-later
//! The log file (S09 §2 item 12): `<data_dir>/logs/rawflow.log`, rotated at 2 MiB, 5 files kept
//! (`rawflow.log`, `.1` to `.4`). No file name beyond the last path component goes in: every line
//! passes `scrub` first. `RotatingFile` is the writer, `FileLogger` the `log::Log` around it.

use crate::error::IpcError;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const KEEP: usize = 5;

/// The last component of a path.
pub fn last_component(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

/// Folders whose full path never reaches the log, also where it holds spaces: the user's home, the data
/// and cache folders and every folder the user added.
static ROOTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Adds a folder to the paths `scrub` hides.
pub fn add_root(path: &Path) {
    let p = path.to_string_lossy().trim_end_matches('/').to_string();
    let mut roots = ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    if p.len() > 1 && !roots.contains(&p) {
        roots.push(p);
    }
}

/// The home, data and cache folders (S09 §2 item 12).
pub fn add_default_roots() {
    if let Some(home) = std::env::var_os("HOME") {
        add_root(Path::new(&home));
    }
    add_root(&rawflow_core::shoot::data_dir());
    add_root(&rawflow_core::shoot::cache_dir());
}

/// `text` with every known root (a path that may hold spaces) replaced by `/…`, then every absolute
/// path (a word that starts with `/`; also after `=` and in `file://` URLs) cut to its last component.
pub fn scrub(text: &str) -> String {
    let mut roots = ROOTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    let mut text = text.to_string();
    for r in &roots {
        text = text.replace(r.as_str(), "/…");
    }
    let text = text.as_str();
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.starts_with('/') {
            out.push_str(last_component(word));
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() || "\"'`,;:=()[]{}<>".contains(c) {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The log line of an error a command returned: its code, the command, and the named data with
/// paths cut (never the message sentence, which may hold a whole path).
pub fn error_line(context: &str, e: &IpcError) -> String {
    let detail = e.detail.as_ref().map(ToString::to_string);
    scrub(&format!(
        "{} {context} {}",
        e.code.as_str(),
        detail.unwrap_or_default()
    ))
}

/// An error line for the log: `E_*` code and context.
pub fn error(context: &str, e: &IpcError) {
    ::log::error!("{}", error_line(context, e));
}

/// A bug the shell caught (`E_IPC_ARG`, `E_INTERNAL`).
pub fn bug(code: &str, what: &str) {
    ::log::error!("{code} {}", scrub(what));
}

/// A panic caught at a boundary, with its backtrace.
pub fn panic_line(what: &str) {
    let trace = std::backtrace::Backtrace::force_capture();
    ::log::error!(
        "E_INTERNAL panic: {} backtrace:\n{}",
        scrub(what),
        scrub(&trace.to_string())
    );
}

/// A log file that rotates before a line would take it past `max` bytes.
pub struct RotatingFile {
    path: PathBuf,
    max: u64,
    keep: usize,
    file: Option<File>,
    size: u64,
}

impl RotatingFile {
    pub fn new(path: PathBuf, max: u64, keep: usize) -> Self {
        Self {
            path,
            max,
            keep,
            file: None,
            size: 0,
        }
    }

    fn numbered(&self, n: usize) -> PathBuf {
        let mut name = self.path.as_os_str().to_os_string();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    }

    fn open(&mut self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = f.metadata()?.len();
        self.file = Some(f);
        Ok(())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        self.file = None;
        let _ = std::fs::remove_file(self.numbered(self.keep.saturating_sub(1)));
        for n in (1..self.keep.saturating_sub(1)).rev() {
            let _ = std::fs::rename(self.numbered(n), self.numbered(n + 1));
        }
        std::fs::rename(&self.path, self.numbered(1))?;
        self.open()
    }

    /// Appends `line` and a newline.
    pub fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        if self.file.is_none() {
            self.open()?;
        }
        let need = line.len() as u64 + 1;
        if self.size > 0 && self.size + need > self.max {
            self.rotate()?;
        }
        if let Some(f) = self.file.as_mut() {
            writeln!(f, "{line}")?;
            self.size += need;
        }
        Ok(())
    }
}

struct FileLogger {
    file: Mutex<RotatingFile>,
}

impl ::log::Log for FileLogger {
    fn enabled(&self, m: &::log::Metadata) -> bool {
        m.level() <= ::log::Level::Info
    }

    fn log(&self, r: &::log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // Every record, also a third-party crate's, passes `scrub`.
        let line = scrub(&format!("{secs} {} {}", r.level(), r.args()));
        let mut f = self.file.lock().unwrap_or_else(|p| p.into_inner());
        let _ = f.write_line(&line);
    }

    fn flush(&self) {}
}

/// Sends the `log` crate's records to `<log_dir>/rawflow.log`. Once per process; a second call does nothing.
pub fn init(log_dir: &Path) {
    add_default_roots();
    let logger = FileLogger {
        file: Mutex::new(RotatingFile::new(
            log_dir.join("rawflow.log"),
            MAX_BYTES,
            KEEP,
        )),
    };
    // One logger for the life of the process, so it is leaked.
    if ::log::set_logger(Box::leak(Box::new(logger))).is_ok() {
        ::log::set_max_level(::log::LevelFilter::Info);
    }
}
