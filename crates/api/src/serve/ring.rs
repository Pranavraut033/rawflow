// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared-memory frame ring (S14 §2.5, §3.3): `<dir>/<pid>-frames.bin`, where `dir` is
//! `<cache_dir>/serve/`. Serve writes Raw-row payloads into it; the client maps it read-only and
//! copies a slot out after checking its `gen` before and after the copy.
//!
//! Slot layout, little-endian: bytes 0–7 `gen` (0 while being written), bytes 8–15 `len`, then
//! `len` payload bytes. Serve only ever writes through the map; it never reads from it.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use memmap2::MmapMut;

/// Slots in the ring, one per preview lane (owner, 2026-12-13).
pub const SLOTS: u32 = 4;

/// The slot header: `gen` u64 and `len` u64.
const HEADER: u64 = 16;

/// The largest payload: a 2560 × 2560 RGBA8 frame plus its 32-byte header (§2.5 item 6).
const MAX_FRAME: u64 = 2560 * 2560 * 4 + 32;

/// Slot stride: header plus the largest frame, rounded up to a 16 KiB page (§3.3).
pub const SLOT_BYTES: u64 = (HEADER + MAX_FRAME).div_ceil(16 * 1024) * (16 * 1024);

/// The file is filled with zeros in chunks of this size before it is mapped (§2.5 item 2).
const FILL_CHUNK: usize = 1 << 20;

/// A ring file is created and locked under its name plus this suffix, then renamed into place,
/// so no sweep ever sees an unlocked `*-frames.bin` of a live serve.
const NEW_SUFFIX: &str = ".new";

/// Every ring file is named `<pid>-frames.bin`.
const SUFFIX: &str = "-frames.bin";

/// Why the ring could not be built or written.
#[derive(Debug)]
pub enum RingError {
    /// The folder, the file, its lock, its fill or its map failed at `path`. The partial file is
    /// already deleted.
    Create { path: PathBuf, source: io::Error },
    /// A payload larger than a slot holds (§2.5 item 6); no slot was changed.
    TooLarge { len: u64, cap: u64 },
    /// A slot range outside the map; the map is sized for every slot, so this is a bug.
    OutOfMap { slot: u64 },
}

impl std::fmt::Display for RingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RingError::Create { path, source } => {
                write!(
                    f,
                    "cannot create the frame ring {}: {source}",
                    path.display()
                )
            }
            RingError::TooLarge { len, cap } => {
                write!(
                    f,
                    "frame payload of {len} bytes is larger than a ring slot ({cap} bytes)"
                )
            }
            RingError::OutOfMap { slot } => write!(f, "ring slot {slot} lies outside the map"),
        }
    }
}

impl std::error::Error for RingError {}

/// Where a write landed: the `FrameRef`'s `slot`, `gen` and `len` (§3.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub slot: u32,
    pub gen: u64,
    pub len: u64,
}

struct Inner {
    map: MmapMut,
    /// The next write's generation; starts at 1.
    next_gen: u64,
}

/// The frame ring. Dropping it deletes the file (§2.9 item 2 step 5).
pub struct Ring {
    path: PathBuf,
    slot_bytes: u64,
    inner: Mutex<Inner>,
    /// Holds the exclusive lock for the ring's whole life (§2.5 item 1).
    _file: File,
}

impl Ring {
    /// Builds the ring in `dir` with [`SLOTS`] slots of `slot_bytes` each ([`SLOT_BYTES`] in
    /// serve): creates `dir` with mode 0700, deletes every other `*-frames.bin` there that it can
    /// lock, creates `<pid>-frames.bin` with mode 0600 already locked exclusively (see
    /// `create_locked`), writes it in full
    /// with zeros, then maps it. On any failure after the file exists, the file is deleted.
    pub fn create(dir: &Path, slot_bytes: u64) -> Result<Ring, RingError> {
        let at = |path: &Path| {
            let path = path.to_path_buf();
            move |source| RingError::Create { path, source }
        };
        // Only `serve/` itself gets 0700; a missing parent gets the usual mode.
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent).map_err(at(parent))?;
        }
        match DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if !(e.kind() == io::ErrorKind::AlreadyExists && dir.is_dir()) => {
                return Err(at(dir)(e))
            }
            _ => {}
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(at(dir))?;

        let path = dir.join(format!("{}{SUFFIX}", std::process::id()));
        let mut file = create_locked(dir, &path).map_err(at(&path))?;
        let built = (|| {
            // Every slot starts 8-byte aligned (the map is page-aligned), which the atomic
            // `gen` stores in `write` need (S14 §2.5 item 12).
            if !slot_bytes.is_multiple_of(8) {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            }
            let total = slot_bytes
                .checked_mul(u64::from(SLOTS))
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            fill(&mut file, total)?;
            // SAFETY (S14 §2.5 item 12): mapping is unsafe because another process could
            // truncate or change the file while it is mapped. Here serve created the file in its
            // own 0700 folder with mode 0600, wrote it in full once and never truncates it; it
            // holds the exclusive lock until it deletes the file; the client maps it read-only;
            // and serve only writes through the map, never reads, so a foreign write cannot
            // change a value Rust relies on.
            #[allow(unsafe_code)]
            let map = unsafe { MmapMut::map_mut(&file) }?;
            Ok(map)
        })();
        match built {
            Ok(map) => Ok(Ring {
                path,
                slot_bytes,
                inner: Mutex::new(Inner { map, next_gen: 1 }),
                _file: file,
            }),
            Err(source) => {
                let _ = fs::remove_file(&path);
                Err(RingError::Create { path, source })
            }
        }
    }

    /// The ring file, reported in `serve_ready.ring`.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `payload` into the next slot under the ring mutex, in the order of §3.3: take
    /// `gen = G`, store `gen = 0` (atomic), release fence, `len` and payload, then a release
    /// store of `gen = G`. A payload larger than a slot is refused before any slot changes.
    pub fn write(&self, payload: &[u8]) -> Result<Written, RingError> {
        let len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        let cap = self.slot_bytes.saturating_sub(HEADER);
        if len > cap {
            return Err(RingError::TooLarge { len, cap });
        }
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let inner = &mut *guard;
        let gen = inner.next_gen;
        let slot = (gen - 1) % u64::from(SLOTS);
        let out_of_map = || RingError::OutOfMap { slot };

        // Every range is taken before the first store, so a failure changes nothing.
        let start = usize::try_from(slot * self.slot_bytes).map_err(|_| out_of_map())?;
        let stride = usize::try_from(self.slot_bytes).map_err(|_| out_of_map())?;
        let mem = inner
            .map
            .get_mut(start..start.saturating_add(stride))
            .ok_or_else(out_of_map)?;
        let (gen_bytes, rest) = mem.split_first_chunk_mut::<8>().ok_or_else(out_of_map)?;
        let (len_bytes, body) = rest.split_first_chunk_mut::<8>().ok_or_else(out_of_map)?;
        let dst = body.get_mut(..payload.len()).ok_or_else(out_of_map)?;
        let gen_ptr: *mut u64 = gen_bytes.as_mut_ptr().cast();
        // SAFETY (S14 §2.5 item 12, second item): `gen_ptr` points at 8 bytes inside the live
        // map, 8-byte aligned (page-aligned map, `slot_bytes % 8 == 0` checked in `create`). The
        // client process reads these bytes concurrently, so they are only ever touched atomically,
        // and no `&mut` to them is used again while the atomic lives (`gen_bytes` is not touched
        // after this line). The ring mutex makes serve the only writer.
        #[allow(unsafe_code)]
        let gen_cell = unsafe { AtomicU64::from_ptr(gen_ptr) };
        inner.next_gen += 1;

        gen_cell.store(0, Ordering::Relaxed);
        fence(Ordering::Release);
        *len_bytes = len.to_le_bytes();
        dst.copy_from_slice(payload);
        // Little-endian on disk; `to_le` is a no-op on arm64 and x86_64.
        gen_cell.store(gen.to_le(), Ordering::Release);

        let slot = u32::try_from(slot).map_err(|_| out_of_map())?;
        Ok(Written { slot, gen, len })
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // Deleted while the lock is still held, so no other serve can take the name first.
        let _ = fs::remove_file(&self.path);
    }
}

/// Sweeps stale rings, then creates `path` (mode 0600) holding its exclusive lock. The file is
/// created and locked as `<path>.new` and only then renamed to `path`, so another serve's sweep
/// can never find it at `path` unlocked and delete it. (`rename` keeps the inode, and the lock
/// belongs to the open file, so it moves with it.)
fn create_locked(dir: &Path, path: &Path) -> io::Result<File> {
    remove_stale(dir);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(NEW_SUFFIX);
    let tmp = PathBuf::from(tmp);
    // A leftover from a dead serve that had our pid.
    let _ = fs::remove_file(&tmp);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let placed = match file.try_lock() {
        Ok(()) => fs::rename(&tmp, path),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::from(io::ErrorKind::WouldBlock)),
        Err(fs::TryLockError::Error(e)) => Err(e),
    };
    match placed {
        Ok(()) => Ok(file),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Writes `total` zero bytes with `std::io::Write`, in 1 MiB chunks, so every page has disk
/// blocks before the map exists (§2.5 item 2).
fn fill(file: &mut File, total: u64) -> io::Result<()> {
    let zeros = vec![0u8; FILL_CHUNK];
    let mut left = total;
    while left > 0 {
        let n = usize::try_from(left).map_or(FILL_CHUNK, |l| l.min(FILL_CHUNK));
        file.write_all(zeros.get(..n).unwrap_or(&zeros))?;
        left = left.saturating_sub(n as u64);
        rawflow_core::failpoint!(
            "ring_create.mid_fill",
            io::Error::from(io::ErrorKind::StorageFull)
        );
    }
    Ok(())
}

/// Deletes every `*-frames.bin` in `dir` that it can lock: its serve is gone (§2.5 item 1).
/// A file another serve holds stays.
fn remove_stale(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ring = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(SUFFIX));
        // ponytail: `*.new` files are never swept (a sweep would race `create_locked` on the
        // temp name). One is left only by a crash between create and rename (microseconds);
        // sweep them by age if one is ever seen.
        if !is_ring {
            continue;
        }
        let Ok(file) = File::open(&path) else {
            continue;
        };
        if file.try_lock().is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Read;
    use std::os::unix::fs::{FileExt, MetadataExt};
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    /// Ring tests run one at a time: failpoints are process-wide, so with the `failpoints`
    /// feature one test's `Error` must never reach another test's `create`.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A fresh, empty folder for one test; `serve/` inside it is the ring folder.
    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("rawflow-api-ring-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d.join("serve")
    }

    /// Reads slot `i` from the file, as the client sees it: `(gen, len, payload)`.
    fn read_slot(path: &Path, stride: u64, i: u64) -> (u64, u64, Vec<u8>) {
        let f = File::open(path).unwrap();
        let mut head = [0u8; 16];
        f.read_exact_at(&mut head, i * stride).unwrap();
        let gen = u64::from_le_bytes(head[..8].try_into().unwrap());
        let len = u64::from_le_bytes(head[8..].try_into().unwrap());
        let mut body = vec![0u8; len as usize];
        f.read_exact_at(&mut body, i * stride + HEADER).unwrap();
        (gen, len, body)
    }

    fn ring_files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(SUFFIX))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn slot_geometry_matches_sheet() {
        assert_eq!(SLOT_BYTES, 26_230_784);
        assert_eq!(SLOT_BYTES % (16 * 1024), 0);
        assert_eq!(SLOT_BYTES * u64::from(SLOTS), 104_923_136);
        const { assert!(HEADER + MAX_FRAME <= SLOT_BYTES) };
    }

    #[test]
    fn s14_a8_ring_generation() {
        let _g = serial();

        // A 1600×1067 frame (32-byte header + RGBA8) lands in slot 0 with gen 1, byte for byte.
        let dir = temp("a8-real");
        let ring = Ring::create(&dir, SLOT_BYTES).unwrap();
        let mut frame = vec![0u8; 32 + 1600 * 1067 * 4];
        frame[0..4].copy_from_slice(&1600u32.to_le_bytes());
        frame[4..8].copy_from_slice(&1067u32.to_le_bytes());
        for (i, b) in frame.iter_mut().enumerate().skip(32) {
            *b = (i % 251) as u8;
        }
        let w = ring.write(&frame).unwrap();
        assert_eq!(
            w,
            Written {
                slot: 0,
                gen: 1,
                len: frame.len() as u64
            }
        );
        let (gen, len, body) = read_slot(ring.path(), SLOT_BYTES, 0);
        assert_eq!((gen, len), (w.gen, w.len));
        assert!(body == frame, "slot payload differs from the frame");
        drop(ring);

        // 9 writes: slots go 0,1,2,3,0,… and the 9th reuses slot 0 with a higher gen.
        let dir = temp("a8-reuse");
        let stride = 64 * 1024;
        let ring = Ring::create(&dir, stride).unwrap();
        let slots: Vec<u32> = (1..=9u8)
            .map(|n| ring.write(&[n; 100]).unwrap().slot)
            .collect();
        assert_eq!(slots, [0, 1, 2, 3, 0, 1, 2, 3, 0]);
        let (gen, len, body) = read_slot(ring.path(), stride, 0);
        assert_eq!((gen, len), (9, 100));
        assert_eq!(body, [9u8; 100]);
        drop(ring);

        // 16 threads × 50 frames of distinct fill: each slot ends holding the frame its gen
        // names, and while they write, the gen an observer reads in each slot only rises.
        let dir = temp("a8-threads");
        let ring = Arc::new(Ring::create(&dir, stride).unwrap());
        let fills: Arc<Mutex<HashMap<u64, u32>>> = Arc::default();
        let done = Arc::new(AtomicBool::new(false));
        let observer = {
            let (path, done) = (ring.path().to_path_buf(), done.clone());
            std::thread::spawn(move || {
                let f = File::open(path).unwrap();
                let mut seen = [0u64; SLOTS as usize];
                let mut copies = Vec::new();
                let mut reads = 0u64;
                let gen_at = |at: u64| {
                    let mut b = [0u8; 8];
                    f.read_exact_at(&mut b, at).unwrap();
                    u64::from_le_bytes(b)
                };
                while !done.load(Ordering::SeqCst) || reads == 0 {
                    for (i, last) in seen.iter_mut().enumerate() {
                        let at = i as u64 * stride;
                        // The client's read: gen, len, copy, gen again (§3.3 "Read order").
                        let gen = gen_at(at);
                        if gen == 0 {
                            continue;
                        }
                        assert!(gen >= *last, "slot {i}: gen {gen} after {last}");
                        *last = gen;
                        let len = gen_at(at + 8);
                        let mut body = vec![0u8; len.min(stride - HEADER) as usize];
                        f.read_exact_at(&mut body, at + HEADER).unwrap();
                        if gen_at(at) == gen {
                            copies.push((gen, len, body));
                        }
                    }
                    reads += 1;
                }
                copies
            })
        };
        let writers: Vec<_> = (0..16u32)
            .map(|t| {
                let (ring, fills) = (ring.clone(), fills.clone());
                std::thread::spawn(move || {
                    for i in 0..50u32 {
                        let tag = t * 50 + i + 1;
                        let payload: Vec<u8> = tag.to_le_bytes().repeat(1024);
                        let w = ring.write(&payload).unwrap();
                        fills.lock().unwrap().insert(w.gen, tag);
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        done.store(true, Ordering::SeqCst);
        let copies = observer.join().unwrap();
        let fills = fills.lock().unwrap();
        assert_eq!(fills.len(), 800);
        // Every copy that passed both gen checks holds exactly the frame its gen names.
        for (gen, len, body) in &copies {
            assert_eq!(*len, 4096, "gen {gen}");
            assert!(
                *body == fills[gen].to_le_bytes().repeat(1024),
                "torn copy passed, gen {gen}"
            );
        }
        for i in 0..u64::from(SLOTS) {
            let (gen, len, body) = read_slot(ring.path(), stride, i);
            assert_eq!(
                gen,
                800 - (u64::from(SLOTS) - 1 - i),
                "slot {i} holds the last gen for it"
            );
            assert_eq!(len, 4096);
            assert_eq!(
                body,
                fills[&gen].to_le_bytes().repeat(1024),
                "slot {i} gen {gen}"
            );
        }
    }

    /// One frame of `w × h` (S09 §3.6 header, then RGBA8 `fill`), as the engine hands it over.
    fn frame_of(w: u32, h: u32, fill: u8) -> Vec<u8> {
        let mut f = vec![0u8; 32];
        f[16..20].copy_from_slice(&w.to_le_bytes());
        f[20..24].copy_from_slice(&h.to_le_bytes());
        f.resize(32 + (w * h * 4) as usize, fill);
        f
    }

    #[test]
    fn s14_a30_oversize_payload() {
        let _g = serial();
        let dir = temp("a30");
        let logs = dir.parent().unwrap().join("logs");
        crate::log::init(&logs);
        let ring = Ring::create(&dir, 1 << 20).unwrap();
        let before = fs::read(ring.path()).unwrap();
        // The ring alone refuses it before any slot changes.
        match ring.write(&vec![7u8; 2 << 20]) {
            Err(RingError::TooLarge { len, cap }) => {
                assert_eq!((len, cap), (2 << 20, (1 << 20) - 16))
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }
        // Through serve's reply path a 2 MiB frame answers `E_INTERNAL` and logs its size.
        let big = frame_of(512, 1024, 7);
        match super::super::server::raw_reply(&ring, "preview_render", &big) {
            super::super::protocol::ReplyBody::Err(e) => {
                assert_eq!(e.code, crate::error::ErrorCode::E_INTERNAL)
            }
            other => panic!("expected E_INTERNAL, got {other:?}"),
        }
        let log = fs::read_to_string(logs.join("rawflow.log")).unwrap_or_default();
        assert!(
            log.contains("E_INTERNAL") && log.contains(&big.len().to_string()),
            "the bug line with the size is missing: {log}"
        );
        assert!(
            fs::read(ring.path()).unwrap() == before,
            "a refused payload changed a slot"
        );
        // The refusals took no gen: the next write is gen 1 in slot 0.
        let w = ring.write(&vec![5u8; 512 * 1024]).unwrap();
        assert_eq!(
            w,
            Written {
                slot: 0,
                gen: 1,
                len: 512 * 1024
            }
        );
        let (gen, len, body) = read_slot(ring.path(), 1 << 20, 0);
        assert_eq!((gen, len), (1, 512 * 1024));
        assert!(body.iter().all(|&b| b == 5));
    }

    #[test]
    fn ring_file_modes_size_lock_and_delete_on_drop() {
        let _g = serial();
        let dir = temp("life");
        // A folder that already exists with a looser mode is tightened to 0700.
        DirBuilder::new().mode(0o755).create(&dir).unwrap();
        let ring = Ring::create(&dir, SLOT_BYTES).unwrap();
        let path = ring.path().to_path_buf();
        assert_eq!(path, dir.join(format!("{}-frames.bin", std::process::id())));
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        let meta = fs::metadata(&path).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(meta.len(), 104_923_136);
        assert!(
            meta.blocks() * 512 >= 104_923_136,
            "ring file is sparse: {} blocks",
            meta.blocks()
        );
        let mut zeros = File::open(&path).unwrap();
        let mut head = [1u8; 4096];
        zeros.read_exact(&mut head).unwrap();
        assert!(head.iter().all(|&b| b == 0));
        // The ring holds the exclusive lock.
        assert!(File::open(&path).unwrap().try_lock().is_err());
        drop(ring);
        assert!(!path.exists());
    }

    #[test]
    fn stale_ring_files_deleted_unless_locked() {
        let _g = serial();
        let dir = temp("stale");
        DirBuilder::new().mode(0o700).create(&dir).unwrap();
        fs::write(dir.join("11-frames.bin"), b"old").unwrap();
        fs::write(dir.join("12-frames.bin"), b"held").unwrap();
        fs::write(dir.join("notes.txt"), b"other").unwrap();
        let held = File::open(dir.join("12-frames.bin")).unwrap();
        held.try_lock().unwrap();
        let ring = Ring::create(&dir, 64 * 1024).unwrap();
        let own = format!("{}-frames.bin", std::process::id());
        let mut want = vec!["12-frames.bin".to_string(), own];
        want.sort();
        assert_eq!(ring_files(&dir), want);
        assert!(dir.join("notes.txt").exists());
        drop(ring);
        assert_eq!(ring_files(&dir), ["12-frames.bin"]);
    }

    /// A second serve's sweep racing `create`: while another thread deletes every ring file it
    /// can lock, each ring that `create` returns still has its file at its path, locked. Each
    /// create gets its own folder and every ring stays alive, because two live serves never share
    /// a file name (it is the pid); reusing one name would test a race serve cannot have.
    #[test]
    fn create_survives_a_racing_sweep() {
        let _g = serial();
        let base = temp("race");
        DirBuilder::new().mode(0o700).create(&base).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        // Each sweeper only looks at the newest folder, so it hits the create window often.
        let newest = Arc::new(Mutex::new(base.join("0")));
        let sweepers: Vec<_> = (0..4)
            .map(|_| {
                let (newest, done) = (newest.clone(), done.clone());
                std::thread::spawn(move || {
                    while !done.load(Ordering::SeqCst) {
                        let dir = newest.lock().unwrap().clone();
                        remove_stale(&dir);
                    }
                })
            })
            .collect();
        let mut rings = Vec::new();
        for i in 0..500 {
            *newest.lock().unwrap() = base.join(i.to_string());
            let ring = Ring::create(&base.join(i.to_string()), 64 * 1024).unwrap();
            let named = fs::metadata(ring.path()).unwrap();
            let held = ring._file.metadata().unwrap();
            assert_eq!((named.dev(), named.ino()), (held.dev(), held.ino()));
            assert!(File::open(ring.path()).unwrap().try_lock().is_err());
            rings.push(ring);
        }
        done.store(true, Ordering::SeqCst);
        for s in sweepers {
            s.join().unwrap();
        }
        // Every ring is still in place once the sweeps stop.
        for ring in &rings {
            assert!(ring.path().exists());
        }
    }

    #[test]
    fn create_fails_when_the_folder_cannot_exist() {
        let _g = serial();
        let base = temp("nodir");
        fs::write(&base, b"a file where the folder should be").unwrap();
        let err = Ring::create(&base, 64 * 1024)
            .err()
            .expect("create must fail");
        match &err {
            RingError::Create { path, .. } => assert_eq!(path, &base),
            other => panic!("expected Create, got {other:?}"),
        }
        assert!(err.to_string().contains(&base.display().to_string()));
    }

    #[cfg(feature = "failpoints")]
    #[test]
    fn failed_fill_deletes_the_partial_file() {
        use rawflow_core::failpoint::{set, Action};
        let _g = serial();
        let _fp = rawflow_core::failpoint::Guard::new();
        set("ring_create.mid_fill", Action::Error);
        let dir = temp("fill");
        let err = Ring::create(&dir, SLOT_BYTES)
            .err()
            .expect("create must fail");
        match &err {
            RingError::Create { path, source } => {
                assert_eq!(
                    path,
                    &dir.join(format!("{}-frames.bin", std::process::id()))
                );
                assert_eq!(source.kind(), io::ErrorKind::StorageFull);
            }
            other => panic!("expected Create, got {other:?}"),
        }
        assert!(err.to_string().contains("frames.bin"), "{err}");
        assert!(ring_files(&dir).is_empty());
    }
}
