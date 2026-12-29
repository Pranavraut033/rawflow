// SPDX-License-Identifier: GPL-3.0-or-later
//! Preview engine (S03): decode once per photo, render the visible rectangle at display scale on
//! the GPU (feature `gpu`) or the CPU, latest request wins. Never exported: export, CLI and
//! goldens use S02's CPU reference.
//!
//! Stage 5 (S02 §3.9, S03 §2.13) is one Catmull-Rom resample of the display-encoded float frame:
//! each frame pixel's source position comes from `geometry::Mapper` (lens, orientation, rotate,
//! flips, straighten, crop), on the CPU path and on the GPU (the same positions, uploaded as a map).
//! A geometry that moves no pixel (at most a crop) adds no pass and no resample.
//!
//! `before` (S03 §2.18) is resolved by the `_doc` forms: `render_doc` with `before` renders
//! `edit::before_doc(doc)`. `render` takes `Params` as given, so its `before` is the caller's.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[cfg(feature = "gpu")]
mod gpu;
mod masks;
pub use masks::{LocalKind, LocalMark, LocalMarks, LocalPoint, LocalPoints};

pub use crate::cull::FocusMap;
use crate::edit::{self, EditDoc, EditError, HslTab, Spot, SpotKind};
use crate::geometry::{self, Mapper};
use crate::lens::Undistort;
use crate::level::{self, GuideLine, Levelled};
use crate::local::{self, Grid, Skipped};
use crate::look::{AutoWb, Params};
use crate::lut::Lut;
use crate::render::{self, CamWb, Frame32, Linear, Look, RenderError};
use crate::retouch::{to_frac, to_px};
use crate::subject::{self, People};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, RwLock, RwLockWriteGuard};
use std::time::{Instant, SystemTime};

/// The notice of the CPU path (S03 §2.3); also the text of the `E_PREVIEW_GPU_LOST` notice.
pub const NOTICE: &str = "Using the slower preview (no graphics acceleration).";
/// Decoded images held at once (S03 §2.7); their byte budget is `mem::limits().preview_budget`.
const MAX_HELD: usize = 3;
/// A level is kept only while its long edge is at most this (S03 §2.10).
const LEVEL_MAX: usize = 4096;
/// Grain seed of a session without a file (`open_linear`); a file's session uses the seed export
/// uses, `render::grain_seed` of the file's BLAKE3.
const SEED: u64 = 0;

/// The grain seed export uses for the photo at `path`: from its BLAKE3 (0 if unreadable).
fn file_seed(path: &Path) -> u64 {
    let hash = std::fs::File::open(path)
        .and_then(|f| blake3::Hasher::new().update_reader(f).map(|h| h.finalize()));
    hash.map_or(SEED, |h| render::grain_seed(h.to_hex().as_str()))
}

/// Which backend renders (S03 §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Gpu { adapter: String },
    Cpu { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Zoom {
    Fit,
    Fill,
    /// 1.0 = 100 %; clamped to 0.05..=8.0.
    Ratio(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct View {
    pub zoom: Zoom,
    /// 0..1 of the cropped output; clamped so the rectangle stays inside.
    pub center: (f32, f32),
    /// Device pixels.
    pub viewport: (u32, u32),
}

#[derive(Debug, Clone)]
pub struct RenderRequest {
    pub request_id: u64,
    pub params: Params,
    pub look: Option<Look>,
    pub view: View,
    pub before: bool,
    pub dragging: bool,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    /// Tints what this mask of `params.local` covers (its place in the list, from 0), also when it does not act.
    pub show_mask: Option<u32>,
    /// Only what has a brightness in this range (0..1, as the histogram's `luma`) keeps its colours; the rest is grey and
    /// darker.
    pub show_tones: Option<[f32; 2]>,
    /// `show_tones` is a range of what the photo's own curve starts from, not of the finished picture.
    pub tones_before_curve: bool,
}

/// What the UI sends (S03 §3.1): a document, not `Params`; fields as `RenderRequest`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocRequest {
    pub request_id: u64,
    pub doc: EditDoc,
    pub view: View,
    pub before: bool,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    pub dragging: bool,
    /// The whole turned picture on its bounding canvas, crop ignored, alpha 0 outside the picture (S03 §2.26).
    #[serde(default)]
    pub uncropped: bool,
    /// Tints what this mask of the document covers, its place in the list from 0 (S03 §2.27).
    #[serde(default)]
    pub show_mask: Option<u32>,
    /// Shows where this range of brightness is, 0..1 from and to: the rest is grey and darker.
    #[serde(default)]
    pub show_tones: Option<[f32; 2]>,
    /// That range is of what the photo's own curve starts from, not of the finished picture.
    #[serde(default)]
    pub tones_before_curve: bool,
}

/// The crop tool's frame of reference (S03 §3.1 `crop_frame`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CropFrame {
    /// `[x, y, w, h]` of the kept picture (crop full) as fractions of the uncropped canvas.
    pub inscribed: [f64; 4],
    /// w/h of the kept picture in pixels.
    pub aspect: f64,
    pub ratios: Vec<edit::CropRatio>,
}

/// A place on the decoded frame, in the fractions a `Spot` stores (S03 §3.1 `retouch_point`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RetouchPoint {
    pub x: f64,
    pub y: f64,
}

/// The source the core proposes for a heal or clone spot, in the fractions a `Spot` stores (S03 §3.1 `retouch_source`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RetouchSource {
    pub sx: f64,
    pub sy: f64,
}

/// Where a spot lies on the shown frame: fractions of its width (`u`) and height (`v`), outside 0..1 when cut off.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RetouchMark {
    pub u: f64,
    pub v: f64,
    /// Radius as a fraction of the shown frame's width.
    pub r: f64,
    /// The source circle's centre; `red_eye` has none. Its radius is `r`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub su: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sv: Option<f64>,
}

/// The marks of a document's spots, in list order, and the full-size output they are fractions of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RetouchMarks {
    pub marks: Vec<RetouchMark>,
    /// Output size in pixels.
    pub ow: u32,
    pub oh: u32,
}

/// Two explain renders differing by at most this in every colour channel (of 255) show `help.no_change` (S12-A16).
pub const NO_CHANGE_MAX: u8 = 2;

/// The largest |a−b| in any R, G or B byte of two RGBA8 buffers (alpha ignored); None when lengths differ.
pub fn max_channel_diff(a: &[u8], b: &[u8]) -> Option<u8> {
    if a.len() != b.len() {
        return None;
    }
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(p, q)| p.iter().zip(q).take(3).map(|(x, y)| x.abs_diff(*y)))
        .max()
        .or(Some(0))
}

/// What an explain render shows (S03 §3.1), both centred at (0.5, 0.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExplainView {
    /// The whole output, as `Fit` with a viewport of `w × h`.
    Fit { w: u32, h: u32 },
    /// `w × h` output pixels at `s = 1`, on the CPU.
    Crop1to1 { w: u32, h: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    Main,
    Hover,
    Explain,
    Look,
}

/// Bytes of S09 §3.6's IPC header. Every frame's `rgba` is allocated with this much spare
/// capacity, so the app can put the header in front of the pixels without a second buffer.
pub const FRAME_HEADER: usize = 32;

#[derive(Debug, Clone)]
pub struct Frame {
    pub request_id: u64,
    pub session: SessionId,
    pub kind: FrameKind,
    pub width: u32,
    pub height: u32,
    /// `width·height·4` bytes, 8-bit sRGB RGBA, with [`FRAME_HEADER`] bytes of spare capacity.
    pub rgba: Vec<u8>,
    pub backend: Backend,
    /// From entry into the call to the bytes being ready.
    pub ms: f32,
    /// True only for the camera's embedded JPEG (S03 §2.22).
    pub embedded: bool,
    /// Masks that are not in a `Main` frame, and why (S02 §3.3c).
    pub skipped_masks: Vec<Skipped>,
}

/// 256 bins each (S03 §2.19). `Vec` rather than `[u32; 256]`: serde has no impl for arrays
/// above 32, and the app receives this as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Histogram {
    pub r: Vec<u32>,
    pub g: Vec<u32>,
    pub b: Vec<u32>,
    pub luma: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub decodes: u64,
    pub uploads: u64,
    pub held: Vec<SessionId>,
}

/// S03 §4. Passes S02's `RenderError` and S01's `E_PRESET_MISSING` (any `EditError` of a `_doc`
/// call) through unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewError {
    Render(RenderError),
    Edit(EditError),
    /// `context` is `open` or `level`.
    Memory {
        context: &'static str,
    },
    Session,
    Superseded,
}

impl PreviewError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Render(e) => e.code(),
            Self::Edit(e) => e.code(),
            Self::Memory { .. } => "E_PREVIEW_MEMORY",
            Self::Session => "E_PREVIEW_SESSION",
            Self::Superseded => "E_PREVIEW_SUPERSEDED",
        }
    }
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Render(e) => e.fmt(f),
            Self::Edit(e) => e.fmt(f),
            Self::Memory { context: "level" } => {
                write!(f, "This photo is too large to preview at this zoom.")
            }
            Self::Memory { .. } => write!(f, "This photo is too large to preview."),
            Self::Session => write!(f, "This photo is no longer open in the preview."),
            Self::Superseded => write!(f, "A newer preview request replaced this one."),
        }
    }
}

impl std::error::Error for PreviewError {}

impl From<RenderError> for PreviewError {
    fn from(e: RenderError) -> Self {
        Self::Render(e)
    }
}

impl From<EditError> for PreviewError {
    fn from(e: EditError) -> Self {
        Self::Edit(e)
    }
}

/// The preset's `Look` and the `Params` of `doc` (S03 §2.25).
fn resolve_doc(doc: &EditDoc) -> Result<(Look, Params), PreviewError> {
    // `to_v1` validates the document and finds the Look; the params are export's (`edit::resolve`).
    let (look, _) = crate::edit::to_v1(doc)?;
    let p = crate::edit::resolve(&look.preset, doc);
    Ok((look, p))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What stage 2 needs from the whole decode at one white balance (S03 §2.5).
#[derive(Debug, Clone, Copy)]
struct Measured {
    auto_ev: f32,
    wb_assist: Option<[f32; 3]>,
    wb_full: Option<[f32; 3]>,
}

impl Measured {
    fn new(px: &[[f32; 3]], cam: Option<&CamWb>) -> Self {
        Self {
            auto_ev: render::auto_ev_balanced(px, cam),
            wb_assist: render::wb_assist(px, AutoWb::Assist, cam),
            wb_full: render::wb_assist(px, AutoWb::Full, cam),
        }
    }

    /// The auto white-balance gains for `mode`.
    fn gains(&self, mode: AutoWb) -> Option<[f32; 3]> {
        match mode {
            AutoWb::Off => None,
            AutoWb::Assist => self.wb_assist,
            AutoWb::Full => self.wb_full,
        }
    }
}

/// `try_reserve` with the `preview.alloc_fail` failpoint (S11 §3.4).
fn reserve<T>(v: &mut Vec<T>, n: usize, context: &'static str) -> Result<(), PreviewError> {
    crate::failpoint!("preview.alloc_fail", PreviewError::Memory { context });
    v.try_reserve_exact(n)
        .map_err(|_| PreviewError::Memory { context })
}

type Stamp = Option<(u64, Option<SystemTime>)>;

fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()))
}

/// Latest-wins state of one (session, kind) lane (S03 §2.17).
#[derive(Default)]
struct Lane {
    max: Option<u64>,
    running: bool,
    waiting: Option<u64>,
}

#[derive(Default)]
struct Lanes {
    main: Lane,
    hover: Lane,
    explain: Lane,
    look: Lane,
}

impl Lanes {
    fn get(&mut self, kind: FrameKind) -> &mut Lane {
        match kind {
            FrameKind::Main => &mut self.main,
            FrameKind::Hover => &mut self.hover,
            FrameKind::Explain => &mut self.explain,
            FrameKind::Look => &mut self.look,
        }
    }
}

struct Session {
    id: SessionId,
    /// File and its size/mtime at `open`; `None` for `open_linear` (cannot be decoded again).
    source: Option<(PathBuf, Stamp)>,
    /// Grain seed (export's, from the file's BLAKE3).
    seed: u64,
    /// The error of a failed re-decode: not tried again (S03 §2.6).
    failed: Mutex<Option<RenderError>>,
    /// Serialises renders on this session.
    work: Mutex<()>,
    lanes: Mutex<Lanes>,
    cv: Condvar,
}

/// Holds a lane's in-flight slot; frees it on drop.
struct InFlight<'a> {
    sess: &'a Session,
    kind: FrameKind,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        lock(&self.sess.lanes).get(self.kind).running = false;
        // Test seam (fp_preview): another request may enter here, before the waiter wakes.
        crate::failpoint!("preview.lane_free");
        self.sess.cv.notify_all();
    }
}

impl Session {
    /// One in flight, one waiting slot holding the highest id; lower ids are superseded.
    fn enter(&self, kind: FrameKind, id: u64) -> Result<InFlight<'_>, PreviewError> {
        let mut lanes = lock(&self.lanes);
        let lane = lanes.get(kind);
        if lane.max.is_some_and(|m| id < m) {
            return Err(PreviewError::Superseded);
        }
        lane.max = Some(id);
        // A free lane is taken at once; whoever was waiting is now behind a newer id.
        lane.waiting = None;
        if !lane.running {
            lane.running = true;
            self.cv.notify_all();
            return Ok(InFlight { sess: self, kind });
        }
        lane.waiting = Some(id);
        // Test seam (S14 §3.6, fp_serve A3): this request holds the waiting slot. It runs with the
        // lanes lock held, so its action only signals and never blocks.
        crate::failpoint!("preview.lane_wait");
        self.cv.notify_all();
        loop {
            lanes = self.cv.wait(lanes).unwrap_or_else(|p| p.into_inner());
            let lane = lanes.get(kind);
            if lane.max != Some(id) || lane.waiting != Some(id) {
                return Err(PreviewError::Superseded);
            }
            if !lane.running {
                lane.running = true;
                lane.waiting = None;
                return Ok(InFlight { sess: self, kind });
            }
        }
    }
}

struct Level {
    w: usize,
    h: usize,
    fit: bool,
    /// `base_key` of the pixels it was made from.
    base: u64,
    px: Arc<Vec<[f32; 3]>>,
}

/// The identity, for the caches, of the full-size pixels a render starts from: the spot list, and whether negative
/// values are kept (`signed`, for a `wb_preset`); 0 for the plain decode.
fn base_key(spots: &[Spot], signed: bool) -> u64 {
    if spots.is_empty() && !signed {
        return 0;
    }
    let mut h = DefaultHasher::new();
    signed.hash(&mut h);
    for s in spots {
        s.kind.hash(&mut h);
        [s.x, s.y, s.r, s.feather].map(f64::to_bits).hash(&mut h);
        [s.sx, s.sy].map(|v| v.map(f64::to_bits)).hash(&mut h);
    }
    h.finish()
}

/// A held decode and what was measured on it at decode time (S03 §2.5).
struct Decoded {
    lin: Linear,
    /// Unique per decode (GPU upload key).
    gen: u64,
    measured: Measured,
    /// `measured` at the last `wb_preset` used, if any.
    measured_wb: Mutex<Option<(CamWb, Measured)>>,
    /// The main faces, looked for on the first render that brightens the photo; empty when the detector failed.
    faces: OnceLock<Vec<[f32; 4]>>,
    /// The last `auto_ev` and the `wb_preset` it was measured at.
    face_ev: Mutex<Option<(Option<CamWb>, f32)>>,
    /// The model's answer, asked for on the first render with a lift or a people mask; `None` when the model failed.
    /// Not set while the model is not installed, so a download works without reopening the photo.
    people: OnceLock<Option<People>>,
    /// The weights of the subject lift, from `people`.
    lift: OnceLock<Vec<f32>>,
    /// The grids of the masks.
    masks: Mutex<local::Kept>,
    /// Bytes in `masks`, kept as `level_px` is.
    mask_bytes: AtomicU64,
    /// `detail.nr` noise σ of the full decode, measured on the first render with NR on.
    nr_sigma: OnceLock<[f32; 3]>,
    /// The last `detail.dehaze` map and the `wb_preset` it was measured at, made on the first render with dehaze on.
    haze: Mutex<Option<HazeAt>>,
    levels: Mutex<Vec<Level>>,
    /// Pixels in `levels`, set under its lock whenever it changes, so `bytes` (called under
    /// `held`) never waits for a render that holds `levels`.
    level_px: AtomicU64,
    /// The full-resolution decode with the retouch spots applied, and its `base_key`; none without spots.
    patched: Mutex<Option<(u64, Pixels)>>,
    /// Pixels in `patched`, kept as `level_px` is.
    patched_px: AtomicU64,
}

type Pixels = Arc<Vec<[f32; 3]>>;
type HazeAt = (Option<CamWb>, Option<Arc<render::HazeMap>>);

impl Decoded {
    /// The decode, its retouched copy, its kept levels and mask grids; its GPU uploads are counted apart (`Engine::gpu_bytes`).
    fn bytes(&self) -> u64 {
        let px = (self.lin.px.len() as u64)
            .saturating_add(self.level_px.load(Ordering::SeqCst))
            .saturating_add(self.patched_px.load(Ordering::SeqCst));
        px.saturating_mul(std::mem::size_of::<[f32; 3]>() as u64)
            .saturating_add(self.mask_bytes.load(Ordering::SeqCst))
    }

    /// The auto exposure the finders and the masks see: as shot, not held back for faces, without target or slider, as export.
    fn seen_ev(&self) -> f32 {
        if self.lin.raw {
            self.measured.auto_ev
        } else {
            0.0
        }
    }

    /// Who is in the photo; the first call runs the model, which takes seconds.
    fn people(&self) -> Option<&People> {
        let find = || {
            crate::failpoint!("preview.find_people");
            let lin = &self.lin;
            let found = subject::find(&lin.px, lin.w, lin.h, self.seen_ev());
            if found.is_none() {
                eprintln!("preview: the subject model failed; no lift and no people mask");
            }
            found
        };
        self.people.get_or_init(find).as_ref()
    }

    /// `measured` at the white balance of `cam`, kept until another one is asked for.
    fn measured_at(&self, cam: Option<&CamWb>) -> Measured {
        let Some(cam) = cam else {
            return self.measured;
        };
        let mut slot = lock(&self.measured_wb);
        match slot.as_ref() {
            Some((c, m)) if c == cam => *m,
            _ => {
                let m = Measured::new(&self.lin.px, Some(cam));
                *slot = Some((*cam, m));
                m
            }
        }
    }

    /// The measured exposure at the white balance of `cam`, held back for faces as export does; kept until another balance
    /// is asked for. The first call that brightens the photo looks for faces.
    fn auto_ev(&self, cam: Option<&CamWb>) -> f32 {
        let (ev, lin) = (self.measured_at(cam).auto_ev, &self.lin);
        if !lin.raw || ev <= 0.0 {
            return ev;
        }
        let mut slot = lock(&self.face_ev);
        match slot.as_ref() {
            Some((c, ev)) if c.as_ref() == cam => *ev,
            _ => {
                let size = (lin.w, lin.h);
                let find =
                    || crate::faces::in_decode(&lin.px, size, lin.orientation, self.seen_ev());
                let faces = self.faces.get_or_init(find);
                let ev = render::spare_faces(ev, &lin.px, size, cam, faces);
                *slot = Some((cam.copied(), ev));
                ev
            }
        }
    }

    /// The dehaze map at the white balance of `cam`, kept until another one is asked for.
    fn haze_at(&self, cam: Option<&CamWb>) -> Option<Arc<render::HazeMap>> {
        let mut slot = lock(&self.haze);
        match slot.as_ref() {
            Some((c, m)) if c.as_ref() == cam => m.clone(),
            _ => {
                let lin = &self.lin;
                let m = render::haze_map(&lin.px, lin.w, lin.h, cam).map(Arc::new);
                *slot = Some((cam.copied(), m.clone()));
                m
            }
        }
    }

    /// The pixels a render reads for `spots`: a patched copy, made when the list changes and dropped when it is
    /// empty. `None` means the decode itself. Measurements always read the decode. Negative values are clamped
    /// before the patch unless `signed`, as export does.
    fn retouched(&self, spots: &[Spot], signed: bool) -> Result<Option<Pixels>, PreviewError> {
        let mut slot = lock(&self.patched);
        let key = base_key(spots, signed);
        if let Some((k, px)) = slot.as_ref() {
            if *k == key {
                return Ok(Some(px.clone()));
            }
        }
        // The old copy goes first, so at most one is held.
        *slot = None;
        self.patched_px.store(0, Ordering::SeqCst);
        if spots.is_empty() {
            return Ok(None);
        }
        let mut px = Vec::new();
        reserve(&mut px, self.lin.px.len(), "level")?;
        px.extend_from_slice(&self.lin.px);
        if !signed {
            px.par_iter_mut().for_each(|c| *c = c.map(|x| x.max(0.0)));
        }
        crate::retouch::apply(&mut px, self.lin.w, self.lin.h, spots);
        let px = Arc::new(px);
        self.patched_px.store(px.len() as u64, Ordering::SeqCst);
        *slot = Some((key, px.clone()));
        Ok(Some(px))
    }

    /// Keep only the levels `keep` accepts, then add `add`; updates `level_px`.
    fn set_levels(
        &self,
        levels: &mut Vec<Level>,
        keep: impl Fn(&Level) -> bool,
        add: Option<Level>,
    ) {
        levels.retain(keep);
        levels.extend(add);
        let px: usize = levels.iter().map(|l| l.px.len()).sum();
        self.level_px.store(px as u64, Ordering::SeqCst);
    }
}

/// Bytes a decode of `path` will hold, from its header (0 when unreadable that way). Called under
/// the decode permit, so concurrent opens never read headers beside full decodes.
fn estimate(path: &Path) -> u64 {
    render::decoded_px(path).map_or(0, |px| {
        px.saturating_mul(std::mem::size_of::<[f32; 3]>() as u64)
    })
}

type Held = (SessionId, Arc<Decoded>);

/// Drop least recently used decodes other than `keep`'s while more than `max` are held or their
/// bytes plus `extra` exceed `room` (S03 §2.7). Returns the generations of the dropped decodes (their GPU uploads go too).
fn evict(
    held: &mut Vec<Held>,
    keep: Option<SessionId>,
    max: usize,
    extra: u64,
    room: u64,
) -> Vec<u64> {
    let mut gone = Vec::new();
    loop {
        let (n, total) = held
            .iter()
            .fold((0usize, 0u64), |(n, t), (_, d)| (n + 1, t + d.bytes()));
        if n <= max && total.saturating_add(extra) <= room {
            break;
        }
        let Some(i) = held.iter().position(|(i, _)| Some(*i) != keep) else {
            break;
        };
        gone.push(held.remove(i).1.gen);
    }
    gone
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

#[derive(Clone, Copy)]
enum Target {
    View {
        view: View,
        dragging: bool,
    },
    /// The whole output with this long edge (at most `s = 1`).
    Whole(f32),
    /// `w × h` output pixels at `s = 1`, centred (S03 §3.1 `Crop1to1`).
    Crop(u32, u32),
}

/// Where a frame comes from (S03 §3.3).
struct Plan {
    s: f32,
    /// Decoded image scaled by `s`.
    level: (usize, usize),
    /// The frame: visible part of the scaled, cropped output (`geometry::output_size` of `level`).
    frame: Rect,
    /// Whether stage 5 moves pixels (orientation, rotate, flip, straighten or lens): the frame is
    /// then a resample of the rectangle; else (at most a crop) it is the rectangle `need`, copied.
    resample: bool,
    /// What the frame reads, in level coordinates.
    need: Rect,
    /// `need` grown by the margin (and the lens shift), clamped to the level.
    grow: Rect,
}

/// The lens knots in use: the photo's and its manual amount (`lens::in_use`), from the full size at every level.
fn lens_knots<'a>(lin: &'a Linear, p: &Params) -> Option<Cow<'a, [f32]>> {
    crate::lens::in_use(lin.knots.as_deref(), p, (lin.w, lin.h))
}

/// Does stage 5 move pixels other than by a crop (S02 §3.9 "identity", "whole-pixel moves")?
fn moves_pixels(g: &geometry::Geometry, orientation: u16, knots: Option<&[f32]>) -> bool {
    matches!(orientation, 3 | 6 | 8)
        || matches!(g.rotate, 90 | 180 | 270)
        || g.flip_h
        || g.flip_v
        || g.straighten.abs() > 0.01
        || g.vertical.abs() > geometry::PERSPECTIVE_EPS
        || g.horizontal.abs() > geometry::PERSPECTIVE_EPS
        || knots.is_some_and(|k| k.len() >= 2)
}

/// `source_map` entry of a pixel off the turned picture (uncropped mode); the shader tests for it too.
const OUTSIDE: f32 = -1.0e9;

/// The source position of every pixel of the plan's frame, in level coordinates (S02 §3.13
/// `output_to_source`); the CPU resample and the GPU's map texture read the same values.
fn source_map(lin: &Linear, p: &Params, pl: &Plan) -> Vec<[f32; 2]> {
    let knots = lens_knots(lin, p);
    let mapper = Mapper::new(&p.geometry, lin.orientation, knots.as_deref(), pl.level);
    let uncropped = p.geometry.uncropped;
    let f = pl.frame;
    let mut map = vec![[0f32; 2]; f.w * f.h];
    map.par_chunks_mut(f.w.max(1))
        .enumerate()
        .for_each(|(j, row)| {
            for (i, m) in row.iter_mut().enumerate() {
                let (px, py) = ((f.x + i) as f32, (f.y + j) as f32);
                let ((x, y), inside) = if uncropped {
                    mapper.map_inside(px, py)
                } else {
                    (mapper.map(px, py), true)
                };
                *m = if inside { [x, y] } else { [OUTSIDE; 2] };
            }
        });
    map
}

/// The identity of `source_map` for the GPU's cache: decode, level, frame and geometry.
#[cfg(feature = "gpu")]
fn map_key(gen: u64, lin: &Linear, p: &Params, pl: &Plan) -> Vec<u64> {
    let g = &p.geometry;
    let mut key = vec![
        gen,
        pl.level.0 as u64,
        pl.level.1 as u64,
        pl.frame.x as u64,
        pl.frame.y as u64,
        pl.frame.w as u64,
        pl.frame.h as u64,
        u64::from(lin.orientation),
        u64::from(g.rotate),
        u64::from(g.flip_h),
        u64::from(g.flip_v),
        g.straighten.to_bits(),
        u64::from(g.vertical.to_bits()),
        u64::from(g.horizontal.to_bits()),
        u64::from(g.uncropped),
    ];
    key.extend(g.crop.iter().map(|c| c.to_bits()));
    // Last, as their number varies.
    key.extend(
        lens_knots(lin, p)
            .iter()
            .flat_map(|k| k.iter())
            .map(|k| u64::from(k.to_bits())),
    );
    key
}

/// Stage 5 on the CPU path: the frame's pixels as samples of the developed rectangle `r`.
fn resample(f: &Frame32, r: Rect, map: &[[f32; 2]], (w, h): (usize, usize)) -> Frame32 {
    let mut px = vec![[0f32; 3]; w * h];
    px.par_iter_mut().zip(map.par_iter()).for_each(|(o, m)| {
        *o = geometry::bicubic(f, m[0] - r.x as f32, m[1] - r.y as f32);
    });
    Frame32 { px, w, h }
}

/// `T` of S03 §3.3: long edge at most 2560, a long edge under 512 treated as 512.
fn target_size((vw, vh): (u32, u32)) -> (f32, f32) {
    let (w, h) = (vw.max(1) as f32, vh.max(1) as f32);
    let long = w.max(h);
    let f = if long > 2560.0 {
        2560.0 / long
    } else if long < 512.0 {
        512.0 / long
    } else {
        1.0
    };
    (w * f, h * f)
}

fn plan(lin: &Linear, p: &Params, target: Target, cpu: bool) -> Plan {
    let g = &p.geometry;
    let knots = lens_knots(lin, p);
    let knots = knots.as_deref();
    let out = geometry::output_size(g, lin.orientation, (lin.w, lin.h));
    let (ow, oh) = (out.0 as f32, out.1 as f32);
    let (s, region, center) = match target {
        Target::Whole(edge) => ((edge / ow.max(oh)).min(1.0), (ow, oh), (0.5, 0.5)),
        Target::Crop(w, h) => (1.0, (w.max(1) as f32, h.max(1) as f32), (0.5, 0.5)),
        Target::View { view, dragging } => {
            let (tw, th) = target_size(view.viewport);
            let (s, rw, rh) = match view.zoom {
                Zoom::Fit => ((tw / ow).min(th / oh).min(1.0), ow, oh),
                Zoom::Fill => {
                    let s = (tw / ow).max(th / oh).min(1.0);
                    (s, ow.min(tw / s), oh.min(th / s))
                }
                Zoom::Ratio(z) => {
                    let z = z.clamp(0.05, 8.0);
                    (z.min(1.0), ow.min(tw / z), oh.min(th / z))
                }
            };
            // CPU drag mode (S03 §2.16): s/2, raised so the frame's long edge is at least 512.
            let s = if dragging && cpu {
                (s / 2.0).max(512.0 / rw.max(rh)).min(s)
            } else {
                s
            };
            (s, (rw, rh), view.center)
        }
    };
    let level = (
        ((lin.w as f32 * s).round() as usize).max(1),
        ((lin.h as f32 * s).round() as usize).max(1),
    );
    let crop = geometry::output_size(g, lin.orientation, level);
    let fw = ((region.0 * s).round() as usize).clamp(1, crop.0);
    let fh = ((region.1 * s).round() as usize).clamp(1, crop.1);
    let at = |c: f32, n: usize, f: usize| {
        ((c.clamp(0.0, 1.0) * n as f32 - f as f32 / 2.0)
            .round()
            .max(0.0) as usize)
            .min(n - f)
    };
    let frame = Rect {
        x: at(center.0, crop.0, fw),
        y: at(center.1, crop.1, fh),
        w: fw,
        h: fh,
    };
    let resample = moves_pixels(g, lin.orientation, knots);
    let mapper = Mapper::new(g, lin.orientation, knots, level);
    let whole = Rect {
        x: 0,
        y: 0,
        w: level.0,
        h: level.1,
    };
    let need = if resample {
        // The bounding box of the frame's edge mapped through the geometry, plus what `geometry::bicubic` reads
        // around a position: `floor − 1` to `floor + 2`. The end is exclusive, so `ceil + 2` covers `floor + 2`
        // for a fraction above 0, and at 0 that pixel has weight 0. (The lens shift is in the margin below.)
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        let steps = 32;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let (x, y) = (
                frame.x as f32 + t * (fw - 1) as f32,
                frame.y as f32 + t * (fh - 1) as f32,
            );
            let (x1, y1) = (
                frame.x as f32 + (fw - 1) as f32,
                frame.y as f32 + (fh - 1) as f32,
            );
            for (px, py) in [(x, frame.y as f32), (x, y1), (frame.x as f32, y), (x1, y)] {
                let (sx, sy) = mapper.map(px, py);
                lo = [lo[0].min(sx), lo[1].min(sy)];
                hi = [hi[0].max(sx), hi[1].max(sy)];
            }
        }
        if lo.iter().chain(&hi).all(|v| v.is_finite()) {
            let a = |v: f32, n: usize| (v.floor() as i64 - 1).clamp(0, n as i64 - 1) as usize;
            let b = |v: f32, n: usize, a: usize| {
                ((v.ceil() as i64 + 2).max(0) as usize).clamp(a + 1, n)
            };
            let (x0, y0) = (a(lo[0], level.0), a(lo[1], level.1));
            let (x1, y1) = (b(hi[0], level.0, x0), b(hi[1], level.1, y0));
            Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            }
        } else {
            whole
        }
    } else {
        // At most a crop: the frame is a copy of the rectangle at the crop's offset.
        let (sx, sy) = mapper.map(frame.x as f32, frame.y as f32);
        Rect {
            x: (sx.round().max(0.0) as usize).min(level.0 - 1),
            y: (sy.round().max(0.0) as usize).min(level.1 - 1),
            w: fw,
            h: fh,
        }
    };
    // Margin (S03 §3.3): clarity radius of the full image + 13, in full-resolution pixels, plus the
    // `nr` reach in rendered pixels, plus the largest lens shift.
    let r = if p.clarity != 0.0 {
        (lin.w.min(lin.h) / 150).max(2)
    } else {
        0
    };
    let shift = crate::lens::max_shift(knots, level.0, level.1).ceil() as usize;
    let m = ((r + 13) as f32 * s).ceil() as usize + render::nr_reach(s) + shift;
    let (gx, gy) = (need.x.saturating_sub(m), need.y.saturating_sub(m));
    let grow = Rect {
        x: gx,
        y: gy,
        w: (need.x + need.w + m).min(level.0) - gx,
        h: (need.y + need.h + m).min(level.1) - gy,
    };
    Plan {
        s,
        level,
        frame,
        resample,
        need,
        grow,
    }
}

/// Box downscale of the `w × h` image to `lw × lh`, only the pixels of `r` (S03 §2.10). At
/// `lw = w` each output pixel is one source pixel, copied exactly. Unless `signed`, negative values count as 0.
fn box_rect(
    src: &[[f32; 3]],
    (w, h): (usize, usize),
    (lw, lh): (usize, usize),
    r: Rect,
    signed: bool,
) -> Result<Vec<[f32; 3]>, PreviewError> {
    let floor = if signed { f32::MIN } else { 0.0 };
    let mut out = Vec::new();
    reserve(&mut out, r.w * r.h, "level")?;
    out.resize(r.w * r.h, [0.0; 3]);
    let span = |i: usize, n: usize, ln: usize| {
        let a = (i * n / ln).min(n.saturating_sub(1));
        (a, ((i + 1) * n / ln).clamp(a + 1, n.max(a + 1)))
    };
    out.par_chunks_mut(r.w.max(1))
        .enumerate()
        .for_each(|(j, row)| {
            let (y0, y1) = span(r.y + j, h, lh);
            for (i, o) in row.iter_mut().enumerate() {
                let (x0, x1) = span(r.x + i, w, lw);
                let mut acc = [0f32; 3];
                for yy in y0..y1 {
                    for p in src.get(yy * w + x0..yy * w + x1).unwrap_or_default() {
                        for (a, v) in acc.iter_mut().zip(p) {
                            *a += v.max(floor);
                        }
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as f32;
                *o = acc.map(|a| a / n);
            }
        });
    Ok(out)
}

/// Pixels of the plan's `grow` at its level: from a kept level when it is at most 4096 on its long
/// edge, else downscaled straight from the decode (S03 §2.10), retouched when the job has spots.
fn region(dec: &Decoded, j: &Job) -> Result<Vec<[f32; 3]>, PreviewError> {
    let (level, r, fit, keep) = (j.pl.level, j.pl.grow, j.fit, j.keep);
    let base = j.patched.as_deref().unwrap_or(&dec.lin.px);
    let full = (dec.lin.w, dec.lin.h);
    let signed = j.p.wb_cam.is_some();
    if level == full || level.0.max(level.1) > LEVEL_MAX {
        return box_rect(base, full, level, r, signed);
    }
    let px = {
        let mut levels = lock(&dec.levels);
        match levels
            .iter()
            .find(|l| (l.w, l.h) == level && l.base == j.base)
        {
            Some(l) => l.px.clone(),
            // Not retained (explain, whole-output renders; S03 §2.10, §3.1): computed from the
            // decode, the levels untouched.
            None if !keep => return box_rect(base, full, level, r, signed),
            None => {
                let whole = Rect {
                    x: 0,
                    y: 0,
                    w: level.0,
                    h: level.1,
                };
                let px = Arc::new(box_rect(base, full, level, whole, signed)?);
                // At most two per session: the Fit level and the current zoom level.
                let new = Level {
                    w: level.0,
                    h: level.1,
                    fit,
                    base: j.base,
                    px: px.clone(),
                };
                dec.set_levels(&mut levels, |l| l.fit != fit, Some(new));
                px
            }
        }
    };
    box_rect(&px, level, level, r, signed)
}

/// The tint of `show_mask` (S03 §2.27): neither clipping colour, and half see-through at weight 1.
const TINT: [f32; 3] = [0.0, 255.0, 128.0];
const TINT_MAX: f32 = 0.5;

/// How bright the places outside `show_tones` stay.
const DIM: f32 = 0.35;

/// Brightness 0..1 of a finished pixel, the measure of the histogram's `luma`.
fn luma(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * (r as f32 / 255.0) + 0.7152 * (g as f32 / 255.0) + 0.0722 * (b as f32 / 255.0)
}

/// Clipping overlay (S03 §2.20), highlights win; under it what `tones` leaves out or, without `tones`, the tint of a mask
/// with the weights `shown`, one per pixel. `start`: the pixels `tones` judges, when not the finished ones.
fn overlay(
    rgba: &mut [u8],
    highlights: bool,
    shadows: bool,
    shown: Option<&[f32]>,
    tones: Option<[f32; 2]>,
    start: Option<&[u8]>,
) {
    if !highlights && !shadows && shown.is_none() && tones.is_none() {
        return;
    }
    for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
        // Off the picture (uncropped mode): alpha 0 stays.
        if px.get(3) == Some(&0) {
            continue;
        }
        let rgb = px.iter().take(3);
        if highlights && rgb.clone().any(|&c| c >= 254) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        } else if shadows && rgb.clone().all(|&c| c <= 1) {
            px.copy_from_slice(&[0, 0, 255, 255]);
        } else if let (Some([lo, hi]), &mut [r, g, b, a]) = (tones, &mut *px) {
            let y = luma(r, g, b);
            let from = match start.and_then(|s| s.get(i * 4..i * 4 + 3)) {
                Some(&[r, g, b]) => luma(r, g, b),
                _ => y,
            };
            // The end belongs to the next range, but white has none.
            if from < lo || (from >= hi && hi < 1.0) {
                let v = (y * DIM * 255.0).round() as u8;
                px.copy_from_slice(&[v, v, v, a]);
            }
        } else if let Some(w) = shown.and_then(|s| s.get(i)).filter(|w| **w > 0.0) {
            for (c, t) in px.iter_mut().zip(TINT) {
                let v = f32::from(*c);
                *c = (v + (t - v) * w * TINT_MAX).round() as u8;
            }
        }
    }
}

/// `p` without the photo's own curve and what comes after it, in the order of `render.rs`.
fn before_curve(p: &Params) -> Params {
    Params {
        curves_photo: Default::default(),
        split: Default::default(),
        lut_strength: 0.0,
        clarity: 0.0,
        fade: 0.0,
        vignette: 0.0,
        grain_amount: 0.0,
        ..p.clone()
    }
}

/// The weight of `g` at every pixel of the plan's frame (any value off the picture).
fn frame_weights(g: &Grid, lin: &Linear, p: &Params, pl: &Plan) -> Vec<f32> {
    let (w, h) = (pl.level.0 as f32, pl.level.1 as f32);
    let at = |x: f32, y: f32| g.at((x + 0.5) / w, (y + 0.5) / h);
    if pl.resample {
        let map = source_map(lin, p, pl);
        return map.par_iter().map(|m| at(m[0], m[1])).collect();
    }
    let n = pl.need;
    (0..n.w * n.h)
        .into_par_iter()
        .map(|i| at((n.x + i % n.w) as f32, (n.y + i / n.w) as f32))
        .collect()
}

/// What one render needs from the request and the session.
struct Job<'a> {
    p: Params,
    auto_ev: f32,
    /// Grain seed of the session.
    seed: u64,
    /// The LUT and its identity (preset key and LUT file), the GPU's bake cache key.
    lut: Option<(String, &'a Lut)>,
    subject: Option<(&'a [f32], f32)>,
    /// `base_key` of the pixels the render starts from, and the decode with the spots applied (`None` without spots).
    base: u64,
    patched: Option<Pixels>,
    pl: Plan,
    fit: bool,
    /// An explain frame (S03 §3.1): always the CPU.
    cpu_only: bool,
    /// Whether a missing level is made and kept (S03 §2.10): not for explain frames, nor for
    /// whole-output renders (histogram, hover, look thumbnails), which would replace the zoom
    /// level.
    keep: bool,
}

pub struct Engine {
    backend: Mutex<Backend>,
    #[cfg(feature = "gpu")]
    gpu: Mutex<Option<gpu::Gpu>>,
    notice: AtomicBool,
    sessions: Mutex<HashMap<SessionId, Arc<Session>>>,
    /// Held decodes, least recently used first.
    held: Mutex<Vec<Held>>,
    /// Bytes of the GPU's uploads (`Gpu::bytes` after its last change), counted against the
    /// budget; mirrored here so `held` is never locked while waiting on the GPU's lock.
    gpu_bytes: AtomicU64,
    next: AtomicU64,
    decodes: AtomicU64,
    uploads: AtomicU64,
    budget: AtomicU64,
    /// Size of the rectangle the last frame developed (test stat, S03-A18).
    last_rect: Mutex<(usize, usize)>,
    /// Largest rectangle (pixels) developed on the GPU; larger frames go to the CPU.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    gpu_cap: AtomicU64,
    /// Test seam: `pause` holds it for writing, every draw reads it.
    gate: RwLock<()>,
    /// The permit its decodes take: `Background` for an engine that serves a batch, not the open photo.
    class: crate::mem::Class,
}

fn cpu(reason: &str) -> Backend {
    Backend::Cpu {
        reason: reason.into(),
    }
}

impl Engine {
    /// Picks the backend (S03 §2.1–2.2); never fails for lack of a GPU.
    pub fn new(prefer_gpu: bool) -> Engine {
        #[cfg(feature = "gpu")]
        let (backend, gpu) = if std::env::var_os("RAWFLOW_NO_GPU").is_some_and(|v| v == "1") {
            (cpu("RAWFLOW_NO_GPU"), None)
        } else if !prefer_gpu {
            (cpu("prefer_gpu false"), None)
        } else {
            match gpu::Gpu::new() {
                Ok(g) => (
                    Backend::Gpu {
                        adapter: g.name().to_string(),
                    },
                    Some(g),
                ),
                Err(e) => {
                    eprintln!("preview: no usable GPU adapter ({e}); using the CPU path");
                    (cpu("no adapter"), None)
                }
            }
        };
        #[cfg(not(feature = "gpu"))]
        let backend = {
            let _ = prefer_gpu;
            cpu("feature off")
        };
        // Sized from the Mac's RAM (S03 §2.7, §2.12).
        let limits = crate::mem::limits();
        Engine {
            backend: Mutex::new(backend),
            #[cfg(feature = "gpu")]
            gpu: Mutex::new(gpu),
            notice: AtomicBool::new(false),
            sessions: Mutex::default(),
            held: Mutex::default(),
            gpu_bytes: AtomicU64::new(0),
            next: AtomicU64::new(1),
            decodes: AtomicU64::new(0),
            uploads: AtomicU64::new(0),
            budget: AtomicU64::new(limits.preview_budget),
            last_rect: Mutex::new((0, 0)),
            gpu_cap: AtomicU64::new(limits.gpu_max_px),
            gate: RwLock::new(()),
            class: crate::mem::Class::Interactive,
        }
    }

    /// An engine of its own for a batch: CPU only, background permits, and it never drops the editor's decodes.
    pub(crate) fn background() -> Engine {
        Engine {
            class: crate::mem::Class::Background,
            ..Engine::new(false)
        }
    }

    pub fn backend(&self) -> Backend {
        lock(&self.backend).clone()
    }

    /// The one-time GPU-lost notice (S03 §2.4) for the app's `preview_notice` event.
    pub fn take_notice(&self) -> Option<(&'static str, &'static str)> {
        self.notice
            .swap(false, Ordering::SeqCst)
            .then_some(("E_PREVIEW_GPU_LOST", NOTICE))
    }

    /// Decode once and measure (S03 §2.5), room made first (S03 §2.7).
    pub fn open(&self, path: &Path) -> Result<SessionId, PreviewError> {
        let st = stamp(path);
        let lin = self.decode_in_room(|| estimate(path), path);
        // A failed decode counts too (S03 §3.2).
        self.decodes.fetch_add(1, Ordering::SeqCst);
        self.start(lin?, Some((path.to_path_buf(), st)), file_seed(path))
    }

    /// A session on an already decoded image (tests; it cannot be decoded again once dropped).
    #[doc(hidden)]
    pub fn open_linear(&self, lin: Linear) -> Result<SessionId, PreviewError> {
        self.start(lin, None, SEED)
    }

    /// Test stat: the passes the GPU ran for the last frame (`None` without a GPU).
    #[cfg(feature = "gpu")]
    #[doc(hidden)]
    pub fn gpu_last_passes(&self) -> Option<usize> {
        lock(&self.gpu).as_ref().map(|g| g.last_passes())
    }

    /// Test stat: `(mask grids sent to the GPU so far, bytes of the texture that holds them now)`.
    #[cfg(feature = "gpu")]
    #[doc(hidden)]
    pub fn gpu_masks(&self) -> Option<(u64, u64)> {
        lock(&self.gpu).as_ref().map(|g| g.masks())
    }

    /// Test stat: `(w, h)` of the rectangle (source plus margin) the last frame developed; on the
    /// GPU the size of the uploaded texture (S03-A18).
    #[doc(hidden)]
    pub fn last_rect(&self) -> (usize, usize) {
        *lock(&self.last_rect)
    }

    /// Test stat: `(w, h)` of the levels the session's decode keeps (S03 §2.10).
    #[doc(hidden)]
    pub fn levels(&self, session: SessionId) -> Vec<(usize, usize)> {
        let held = lock(&self.held);
        let Some((_, d)) = held.iter().find(|(i, _)| *i == session) else {
            return Vec::new();
        };
        let levels = lock(&d.levels);
        levels.iter().map(|l| (l.w, l.h)).collect()
    }

    /// Test stat: what is measured on the full decode as shot, `(auto_ev held back for faces, assist gains, full gains)`
    /// (S03 §2.5, S03-A34).
    #[doc(hidden)]
    #[allow(clippy::type_complexity)]
    pub fn measured(
        &self,
        session: SessionId,
    ) -> Option<(f32, Option<[f32; 3]>, Option<[f32; 3]>)> {
        let d = {
            let held = lock(&self.held);
            held.iter().find(|(i, _)| *i == session)?.1.clone()
        };
        let m = d.measured;
        Some((d.auto_ev(None), m.wb_assist, m.wb_full))
    }

    /// Test hook: the byte budget of held decodes (default `mem::limits().preview_budget`).
    #[doc(hidden)]
    pub fn set_budget(&self, bytes: u64) {
        self.budget.store(bytes, Ordering::SeqCst);
    }

    /// Test hook: the largest rectangle (pixels) developed on the GPU (default
    /// `mem::limits().gpu_max_px`).
    #[doc(hidden)]
    pub fn set_gpu_cap(&self, px: u64) {
        self.gpu_cap.store(px, Ordering::SeqCst);
    }

    /// Test hook: every draw waits while the returned guard lives (requests still enter lanes).
    #[doc(hidden)]
    pub fn pause(&self) -> RwLockWriteGuard<'_, ()> {
        self.gate.write().unwrap_or_else(|p| p.into_inner())
    }

    /// Test hook: a lane's `(max id, running, waiting id)`.
    #[doc(hidden)]
    pub fn lane(
        &self,
        session: SessionId,
        kind: FrameKind,
    ) -> Option<(Option<u64>, bool, Option<u64>)> {
        let sess = self.session(session).ok()?;
        let mut lanes = lock(&sess.lanes);
        let l = lanes.get(kind);
        Some((l.max, l.running, l.waiting))
    }

    /// Test probe (S02-A35): the shader's grain `noise` bits for each `[seed low, seed high, x, y]`;
    /// `None` without a GPU.
    #[cfg(feature = "gpu")]
    #[doc(hidden)]
    pub fn gpu_probe_noise(&self, triples: &[[u32; 4]]) -> Option<Vec<u32>> {
        let w = 1024usize;
        let h = triples.len().div_ceil(w).max(1);
        let mut texels: Vec<u32> = triples.iter().flatten().copied().collect();
        texels.resize(w * h * 4, 0);
        let mut out = lock(&self.gpu)
            .as_mut()?
            .probe(true, &texels, (w as u32, h as u32))
            .ok()?;
        out.truncate(triples.len());
        Some(out)
    }

    /// Test probe (S02-A35): the grain cell indices of `n` pixels at `size`, built as a render
    /// builds them, uploaded, and read back through the shader; `None` without a GPU.
    #[cfg(feature = "gpu")]
    #[doc(hidden)]
    pub fn gpu_probe_cells(&self, size: f32, n: usize) -> Option<Vec<u32>> {
        let cells = grain_cells(0, n, size);
        lock(&self.gpu)
            .as_mut()?
            .probe(false, &cells, (n as u32, 1))
            .ok()
    }

    fn start(
        &self,
        lin: Linear,
        source: Option<(PathBuf, Stamp)>,
        seed: u64,
    ) -> Result<SessionId, PreviewError> {
        let id = SessionId(self.next.fetch_add(1, Ordering::SeqCst));
        self.hold(id, lin, false)?;
        lock(&self.sessions).insert(
            id,
            Arc::new(Session {
                id,
                source,
                seed,
                failed: Mutex::new(None),
                work: Mutex::new(()),
                lanes: Mutex::default(),
                cv: Condvar::new(),
            }),
        );
        Ok(id)
    }

    /// The bytes held decodes may use: the budget less the GPU's uploads, which count for at most
    /// half the budget so a large upload never leaves no room for the active decode (S03 §2.7,
    /// §2.12).
    fn room(&self) -> u64 {
        let budget = self.budget.load(Ordering::SeqCst);
        budget - self.gpu_bytes.load(Ordering::SeqCst).min(budget / 2)
    }

    /// Forget the GPU uploads of dropped decodes.
    fn forget_gpu(&self, gens: &[u64]) {
        #[cfg(feature = "gpu")]
        if !gens.is_empty() {
            if let Some(g) = lock(&self.gpu).as_mut() {
                for &gen in gens {
                    g.forget(gen);
                }
                self.gpu_bytes.store(g.bytes(), Ordering::SeqCst);
            }
        }
        #[cfg(not(feature = "gpu"))]
        let _ = gens;
    }

    /// Decode `path` under a decode permit of the engine's class, room made first under the same permit
    /// (S03 §2.7): every decode in flight has evicted for itself, so concurrent opens cannot all
    /// make room against the same `held` and then decode at once. Lock order: permit, `held`.
    fn decode_in_room(
        &self,
        est: impl FnOnce() -> u64,
        path: &Path,
    ) -> Result<Linear, RenderError> {
        let _permit = crate::mem::acquire(self.class);
        self.make_room(est());
        crate::failpoint!("preview.decode", RenderError::DecodeCorrupt);
        render::decode(path)
    }

    /// Evict before decoding (S03 §2.7): drop least recently used decodes until they number at most
    /// `MAX_HELD − 1` and their bytes leave room for `est` more.
    fn make_room(&self, est: u64) {
        // A decode over the whole budget fails in `hold` (`E_PREVIEW_MEMORY`); drop nothing for it.
        if est > self.budget.load(Ordering::SeqCst) {
            return;
        }
        let room = self.room();
        let gone = evict(&mut lock(&self.held), None, MAX_HELD - 1, est, room);
        self.forget_gpu(&gone);
    }

    /// Back within the budget after a render that may have made a level (S03 §2.7, §2.10): drop
    /// least recently used decodes other than `keep`'s; if `keep`'s alone is still over, its zoom
    /// level goes (the `Fit` level stays). Never called while a `levels` lock is held.
    fn trim_held(&self, keep: SessionId) {
        let room = self.room();
        let (gone, over) = {
            let mut held = lock(&self.held);
            let gone = evict(&mut held, Some(keep), MAX_HELD, 0, room);
            let total: u64 = held.iter().map(|(_, d)| d.bytes()).sum();
            let over = (total > room)
                .then(|| {
                    held.iter()
                        .find(|(i, _)| *i == keep)
                        .map(|(_, d)| d.clone())
                })
                .flatten();
            (gone, over)
        };
        // `held` released first: `levels` is never taken under it here.
        if let Some(d) = over {
            d.set_levels(&mut lock(&d.levels), |l| l.fit, None);
        }
        self.forget_gpu(&gone);
    }

    /// Measure a decode and hold it; drop least recently used decodes beyond 3 or the budget,
    /// never `id`'s (S03 §2.7; `make_room` ran under the permit before the decode, this catches
    /// what other permit holders added meanwhile). `reopen`: a re-decode, refused if the session closed meanwhile.
    fn hold(&self, id: SessionId, lin: Linear, reopen: bool) -> Result<Arc<Decoded>, PreviewError> {
        // ponytail: rawler and `image` allocate the decode themselves; the budget check stands in
        // for `try_reserve` of the decoded image.
        let bytes = (lin.px.len() * std::mem::size_of::<[f32; 3]>()) as u64;
        crate::failpoint!(
            "preview.alloc_fail",
            PreviewError::Memory { context: "open" }
        );
        let budget = self.budget.load(Ordering::SeqCst);
        if bytes > budget {
            return Err(PreviewError::Memory { context: "open" });
        }
        let d = Arc::new(Decoded {
            gen: self.next.fetch_add(1, Ordering::SeqCst),
            measured: Measured::new(&lin.px, None),
            measured_wb: Mutex::default(),
            faces: OnceLock::new(),
            face_ev: Mutex::default(),
            people: OnceLock::new(),
            lift: OnceLock::new(),
            masks: Mutex::default(),
            mask_bytes: AtomicU64::new(0),
            nr_sigma: OnceLock::new(),
            haze: Mutex::default(),
            levels: Mutex::default(),
            level_px: AtomicU64::new(0),
            patched: Mutex::default(),
            patched_px: AtomicU64::new(0),
            lin,
        });
        let room = self.room();
        let mut held = lock(&self.held);
        // `close` removes the session before its decode, so under `held` this check is final.
        if reopen && !lock(&self.sessions).contains_key(&id) {
            return Err(PreviewError::Session);
        }
        held.retain(|(i, _)| *i != id);
        held.push((id, d.clone()));
        let gone = evict(&mut held, Some(id), MAX_HELD, 0, room);
        drop(held);
        self.forget_gpu(&gone);
        Ok(d)
    }

    /// The session's decode: the held one, decoding again if it was dropped (S03 §2.7). A failed decode is
    /// remembered and not retried.
    fn decoded(&self, sess: &Session) -> Result<Arc<Decoded>, PreviewError> {
        {
            let mut held = lock(&self.held);
            if let Some(i) = held.iter().position(|(id, _)| *id == sess.id) {
                let e = held.remove(i);
                let d = e.1.clone();
                held.push(e);
                return Ok(d);
            }
        }
        let Some((path, st)) = &sess.source else {
            return Err(PreviewError::Session);
        };
        if let Some(e) = lock(&sess.failed).as_ref() {
            return Err(e.clone().into());
        }
        if stamp(path) != *st {
            return Err(PreviewError::Session);
        }
        let lin = self.decode_in_room(|| estimate(path), path);
        self.decodes.fetch_add(1, Ordering::SeqCst);
        let lin = lin.inspect_err(|e| *lock(&sess.failed) = Some(e.clone()))?;
        self.hold(sess.id, lin, true)
    }

    fn session(&self, id: SessionId) -> Result<Arc<Session>, PreviewError> {
        lock(&self.sessions)
            .get(&id)
            .cloned()
            .ok_or(PreviewError::Session)
    }

    pub(crate) fn session_for_path(&self, path: &Path) -> Option<SessionId> {
        lock(&self.sessions)
            .values()
            .find(|s| s.source.as_ref().is_some_and(|(p, _)| p == path))
            .map(|s| s.id)
    }

    pub fn close(&self, session: SessionId) {
        lock(&self.sessions).remove(&session);
        let mut held = lock(&self.held);
        let gone: Vec<u64> = held
            .iter()
            .filter(|(i, _)| *i == session)
            .map(|(_, d)| d.gen)
            .collect();
        held.retain(|(i, _)| *i != session);
        drop(held);
        self.forget_gpu(&gone);
    }

    pub fn stats(&self) -> Stats {
        Stats {
            decodes: self.decodes.load(Ordering::SeqCst),
            uploads: self.uploads.load(Ordering::SeqCst),
            held: lock(&self.held).iter().map(|(i, _)| *i).collect(),
        }
    }

    /// Blocking render of the request's view (S03 §2.6–2.20).
    pub fn render(&self, session: SessionId, req: &RenderRequest) -> Result<Frame, PreviewError> {
        let t0 = Instant::now();
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Main, req.request_id)?;
        // Test seam (S14 §3.6, fp_serve A3): the lane is entered, the render has not started.
        crate::failpoint!("preview.before_render");
        let target = Target::View {
            view: req.view,
            dragging: req.dragging,
        };
        let (img, backend, masks) = self.draw_masks(
            &sess,
            &req.params,
            req.look.as_ref(),
            target,
            false,
            req.before,
            req.show_mask.map(|i| i as usize),
        )?;
        let start = match req.show_tones.is_some() && req.tones_before_curve {
            true => {
                let p = before_curve(&req.params);
                let look = req.look.as_ref();
                Some(self.draw(&sess, &p, look, target, false, req.before)?.0.px)
            }
            false => None,
        };
        let mut f = frame(img, backend);
        overlay(
            &mut f.rgba,
            req.clip_highlights,
            req.clip_shadows,
            masks.shown.as_deref(),
            req.show_tones,
            start.as_deref(),
        );
        f.skipped_masks = masks.skipped;
        Ok(f.done(req.request_id, session, FrameKind::Main, t0))
    }

    /// Preset hover (S03 §2.21): the whole output, long edge 320, own latest-wins lane. With `view` it
    /// is that view (the region, size and zoom of the main frame, not dragging) so it lines up with it.
    pub fn hover(
        &self,
        session: SessionId,
        request_id: u64,
        p: &Params,
        look: Option<&Look>,
        view: Option<View>,
    ) -> Result<Frame, PreviewError> {
        let t0 = Instant::now();
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Hover, request_id)?;
        let target = view.map_or(Target::Whole(320.0), |view| Target::View {
            view,
            dragging: false,
        });
        let (img, backend) = self.draw(&sess, p, look, target, false, false)?;
        Ok(frame(img, backend).done(request_id, session, FrameKind::Hover, t0))
    }

    /// Histogram of the whole output from its own render, long edge 512 (S03 §2.19).
    pub fn histogram(
        &self,
        session: SessionId,
        p: &Params,
        look: Option<&Look>,
    ) -> Result<Histogram, PreviewError> {
        self.bins(session, p, look, false)
    }

    /// `histogram`; with `cpu_only` always from the CPU, so that it is the same with and without a GPU.
    fn bins(
        &self,
        session: SessionId,
        p: &Params,
        look: Option<&Look>,
        cpu_only: bool,
    ) -> Result<Histogram, PreviewError> {
        let sess = self.session(session)?;
        let (img, _) = self.draw(&sess, p, look, Target::Whole(512.0), cpu_only, false)?;
        let mut h = Histogram {
            r: vec![0; 256],
            g: vec![0; 256],
            b: vec![0; 256],
            luma: vec![0; 256],
        };
        let add = |bins: &mut Vec<u32>, v: usize| {
            if let Some(b) = bins.get_mut(v) {
                *b += 1;
            }
        };
        for p in img.px.chunks_exact(4) {
            let &[r, g, b, _] = p else { continue };
            add(&mut h.r, r as usize);
            add(&mut h.g, g as usize);
            add(&mut h.b, b as usize);
            add(
                &mut h.luma,
                (luma(r, g, b) * 255.0).round().clamp(0.0, 255.0) as usize,
            );
        }
        Ok(h)
    }

    /// `render` of a document (S03 §2.25): resolves it, then as `render`.
    pub fn render_doc(&self, session: SessionId, req: &DocRequest) -> Result<Frame, PreviewError> {
        // `before` renders S05's "before" document (S03 §2.18).
        let before = req.before.then(|| crate::edit::before_doc(&req.doc));
        let (look, mut params) = resolve_doc(before.as_ref().unwrap_or(&req.doc))?;
        params.geometry.uncropped = req.uncropped;
        self.render(
            session,
            &RenderRequest {
                request_id: req.request_id,
                params,
                look: Some(look),
                view: req.view,
                before: req.before,
                dragging: req.dragging,
                clip_highlights: req.clip_highlights,
                clip_shadows: req.clip_shadows,
                show_mask: req.show_mask,
                show_tones: req.show_tones,
                tones_before_curve: req.tones_before_curve,
            },
        )
    }

    /// `histogram` of a document (S03 §2.25).
    pub fn histogram_doc(
        &self,
        session: SessionId,
        doc: &EditDoc,
    ) -> Result<Histogram, PreviewError> {
        let (look, params) = resolve_doc(doc)?;
        self.histogram(session, &params, Some(&look))
    }

    /// `histogram_doc` from the CPU, the pixel reference: what Auto measures light on.
    pub(crate) fn histogram_ref(
        &self,
        session: SessionId,
        doc: &EditDoc,
    ) -> Result<Histogram, PreviewError> {
        let (look, params) = resolve_doc(doc)?;
        self.bins(session, &params, Some(&look), true)
    }

    /// `f` on a session of the file at `path`: reuses an open session on `path` when there is one,
    /// else decodes in a temporary session that is closed on return.
    pub(crate) fn on_path<T>(
        &self,
        path: &Path,
        f: impl Fn(SessionId) -> Result<T, PreviewError>,
    ) -> Result<T, PreviewError> {
        if let Some(id) = self.session_for_path(path) {
            match f(id) {
                Err(PreviewError::Session) => {}
                other => return other,
            }
        }
        let id = self.open(path)?;
        let res = f(id);
        self.close(id);
        res
    }

    /// `histogram_doc` for the file at `path` (`on_path`).
    pub fn histogram_path(&self, path: &Path, doc: &EditDoc) -> Result<Histogram, PreviewError> {
        resolve_doc(doc)?;
        self.on_path(path, |id| self.histogram_doc(id, doc))
    }

    /// Focus peaking of the whole output: the in-focus edges, as [`crate::cull::focus_peaks`] marks them on the luma
    /// of a 1024 px render.
    pub fn focus_map(
        &self,
        session: SessionId,
        p: &Params,
        look: Option<&Look>,
    ) -> Result<FocusMap, PreviewError> {
        let sess = self.session(session)?;
        let (img, _) = self.draw(&sess, p, look, Target::Whole(1024.0), false, false)?;
        let mut px = Vec::with_capacity(img.w * img.h);
        for p in img.px.chunks_exact(4) {
            let &[r, g, b, _] = p else { continue };
            let y = (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0;
            px.push(y);
        }
        let grey = crate::cull::Grey {
            w: img.w,
            h: img.h,
            px,
        };
        Ok(crate::cull::focus_peaks(&grey))
    }

    /// `focus_map` of a document.
    pub fn focus_map_doc(
        &self,
        session: SessionId,
        doc: &EditDoc,
    ) -> Result<FocusMap, PreviewError> {
        let (look, params) = resolve_doc(doc)?;
        self.focus_map(session, &params, Some(&look))
    }

    /// `render::nr_sigma` of `session`'s decode, cached on the held decode.
    pub fn nr_sigma(&self, session: SessionId) -> Result<[f32; 3], PreviewError> {
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let lin = &dec.lin;
        Ok(*dec
            .nr_sigma
            .get_or_init(|| render::nr_sigma(&lin.px, lin.w, lin.h)))
    }

    /// `render::nr_sigma` for the file at `path` (`on_path`).
    pub fn nr_sigma_path(&self, path: &Path) -> Result<[f32; 3], PreviewError> {
        self.on_path(path, |id| self.nr_sigma(id))
    }

    /// The full white-balance correction of `session`'s photo as shot; `None` when it has nothing to go by. Measured on a
    /// 512 px copy: between neighbouring pixels of the full decode it is mostly noise, which made every RAW too green.
    // shortcut: a soft photo at a very high ISO keeps some of that lean; subtract `nr_sigma` if it shows.
    pub(crate) fn wb_full(&self, session: SessionId) -> Result<Option<[f32; 3]>, PreviewError> {
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let (w, h) = (dec.lin.w, dec.lin.h);
        let k = (w.max(h) as f32 / 512.0).max(1.0);
        let [sw, sh] = [w, h].map(|n| ((n as f32 / k).round() as usize).max(1));
        let whole = Rect {
            x: 0,
            y: 0,
            w: sw,
            h: sh,
        };
        let px = box_rect(&dec.lin.px, (w, h), (sw, sh), whole, false)?;
        // The estimate leaves out what is nearly black or blown: a few pixels do not speak for the photo.
        let usable = px
            .iter()
            .filter(|p| p.iter().all(|c| (0.002..0.95).contains(c)))
            .count();
        if usable * 50 < px.len() {
            return Ok(None);
        }
        Ok(render::wb_assist(&px, AutoWb::Full, None))
    }

    /// Preset hover of a document (S03 §3.1): `doc` with its preset replaced by the installed
    /// `preset_id` at strength 1.0, then as `hover`. Without one, `doc` as it is (a History step, S15 §3.7).
    // ponytail: only the preset reference and strength change; S05's apply-preset (Phase 3) may
    // also reset other fields, and this follows it then.
    pub fn hover_doc(
        &self,
        session: SessionId,
        request_id: u64,
        doc: &EditDoc,
        preset_id: Option<&str>,
        view: Option<View>,
    ) -> Result<Frame, PreviewError> {
        let doc = match preset_id {
            Some(id) => with_preset(doc, id)?,
            None => doc.clone(),
        };
        let (look, params) = resolve_doc(&doc)?;
        self.hover(session, request_id, &params, Some(&look), view)
    }

    /// Look-card thumbnails of a document (S03 §3.1): one `hover_doc`-style render per installed
    /// `preset_ids` entry (in order, strength 1.0) at long edge `long_edge`, on the own Look
    /// lane, which is entered once for the whole batch.
    pub fn look_thumbs_doc(
        &self,
        session: SessionId,
        request_id: u64,
        doc: &EditDoc,
        preset_ids: &[String],
        long_edge: u32,
    ) -> Result<Vec<Frame>, PreviewError> {
        let t0 = Instant::now();
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Look, request_id)?;
        let mut frames = Vec::with_capacity(preset_ids.len());
        for id in preset_ids {
            let doc = with_preset(doc, id)?;
            let (look, params) = resolve_doc(&doc)?;
            let (img, backend) = self.draw(
                &sess,
                &params,
                Some(&look),
                Target::Whole(long_edge as f32),
                false,
                false,
            )?;
            frames.push(frame(img, backend).done(request_id, session, FrameKind::Look, t0));
        }
        Ok(frames)
    }

    /// S12's "?" renders (S03 §3.1): `Fit` is `render_doc` at `Fit` with viewport `w × h`;
    /// `Crop1to1` is the centre `w × h` output pixels at `s = 1`, on the CPU. Own latest-wins
    /// lane; it waits for a render in flight rather than cancelling it.
    pub fn explain_doc(
        &self,
        session: SessionId,
        request_id: u64,
        doc: &EditDoc,
        view: ExplainView,
    ) -> Result<Frame, PreviewError> {
        let t0 = Instant::now();
        let (look, params) = resolve_doc(doc)?;
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Explain, request_id)?;
        self.explain_frame(&sess, session, request_id, &look, &params, view, t0)
    }

    /// S12's "?" in one call: `edit::explain_plan`, both documents resolved, the Explain lane entered once (like
    /// `look_thumbs_doc`), both drawn as `explain_doc` draws them. Returns `[a, b]`, or `[a]` alone when both have
    /// the same size and `max_channel_diff <= NO_CHANGE_MAX`: one frame means "no visible change".
    pub fn explain_pair_doc(
        &self,
        session: SessionId,
        request_id: u64,
        doc: &EditDoc,
        control: &str,
        tab: HslTab,
    ) -> Result<Vec<Frame>, PreviewError> {
        let t0 = Instant::now();
        let plan = edit::explain_plan(doc, control, tab)?;
        let [d0, d1] = &plan.docs;
        let (look0, params0) = resolve_doc(d0)?;
        let (look1, params1) = resolve_doc(d1)?;
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Explain, request_id)?;
        let a = self.explain_frame(&sess, session, request_id, &look0, &params0, plan.view, t0)?;
        let b = self.explain_frame(&sess, session, request_id, &look1, &params1, plan.view, t0)?;
        let same = (a.width, a.height) == (b.width, b.height)
            && max_channel_diff(&a.rgba, &b.rgba).is_some_and(|d| d <= NO_CHANGE_MAX);
        Ok(if same { vec![a] } else { vec![a, b] })
    }

    #[allow(clippy::too_many_arguments)]
    fn explain_frame(
        &self,
        sess: &Session,
        session: SessionId,
        request_id: u64,
        look: &Look,
        params: &Params,
        view: ExplainView,
        t0: Instant,
    ) -> Result<Frame, PreviewError> {
        let target = match view {
            ExplainView::Fit { w, h } => Target::View {
                view: View {
                    zoom: Zoom::Fit,
                    center: (0.5, 0.5),
                    viewport: (w, h),
                },
                dragging: false,
            },
            ExplainView::Crop1to1 { w, h } => Target::Crop(w, h),
        };
        let (img, backend) = self.draw(sess, params, Some(look), target, true, false)?;
        Ok(frame(img, backend).done(request_id, session, FrameKind::Explain, t0))
    }

    /// The grey-point picker (S03 §3.1): `(u, v)` in 0..1 of the displayed image, mapped to the
    /// decoded image with `geometry::view_to_source` and the lens, then S02's `pick_white`.
    pub fn pick_white(
        &self,
        session: SessionId,
        doc: &EditDoc,
        u: f32,
        v: f32,
    ) -> Result<[f32; 2], PreviewError> {
        let (_, mut p) = resolve_doc(doc)?;
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let lin = &dec.lin;
        p.wb_auto = dec
            .measured_at(CamWb::new(lin, p.wb_preset).as_ref())
            .gains(p.auto_wb);
        let (mut su, mut sv) =
            geometry::view_to_source(u, v, &p.geometry, lin.orientation, lin.w, lin.h);
        let (w, h) = (lin.w as f32, lin.h as f32);
        let knots = lens_knots(lin, &p);
        if let Some(l) = knots.as_deref().and_then(|k| Undistort::new(k, w, h)) {
            let (x, y) = l.map(su * w - 0.5, sv * h - 0.5);
            (su, sv) = ((x + 0.5) / w, (y + 0.5) / h);
        }
        Ok(render::pick_white(lin, &p, su, sv)?)
    }

    /// The crop frame of `doc` (S03 §3.1): where the kept picture lies on the uncropped canvas, its
    /// aspect and the ratio menu for that aspect (`geometry::crop_space`, `edit::crop_ratios`).
    pub fn crop_frame(&self, session: SessionId, doc: &EditDoc) -> Result<CropFrame, PreviewError> {
        let (_, p) = resolve_doc(doc)?;
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let lin = &dec.lin;
        let (inscribed, aspect) =
            geometry::crop_space(&p.geometry, lin.orientation, (lin.w, lin.h));
        Ok(CropFrame {
            inscribed,
            aspect,
            ratios: edit::crop_ratios(aspect),
        })
    }

    /// `doc` straightened by one to four lines drawn on the shown frame (`level.rs`, S15 §3.5); `uncropped` as in
    /// `DocRequest`. Writes nothing.
    pub fn level_lines(
        &self,
        session: SessionId,
        doc: &EditDoc,
        lines: &[GuideLine],
        uncropped: bool,
    ) -> Result<Levelled, PreviewError> {
        let (_, mut p) = resolve_doc(doc)?;
        p.geometry.uncropped = uncropped;
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let lin = &dec.lin;
        let full = (lin.w, lin.h);
        Ok(level::by_lines(
            doc,
            &p.geometry,
            lin.orientation,
            full,
            lines,
        )?)
    }

    /// `level_lines` for the file at `path` (`on_path`), the lines drawn on the photo as `doc` crops it.
    pub fn level_lines_path(
        &self,
        path: &Path,
        doc: &EditDoc,
        lines: &[GuideLine],
    ) -> Result<Levelled, PreviewError> {
        self.on_path(path, |id| self.level_lines(id, doc, lines, false))
    }

    /// The place on the decoded frame under `(u, v)`, 0..1 of the shown frame, lens correction included (a click of the
    /// retouch tool). `uncropped` as in `DocRequest`. A click off the picture gives the nearest place on its edge.
    pub fn retouch_point(
        &self,
        session: SessionId,
        doc: &EditDoc,
        u: f64,
        v: f64,
        uncropped: bool,
    ) -> Result<RetouchPoint, PreviewError> {
        self.mapped(session, doc, uncropped, |m, dec, (ow, oh)| {
            let lin = &dec.lin;
            let (x, y) = m.map(to_px(u, ow), to_px(v, oh));
            // Past a perspective's horizon there is no place: the corner, not a NaN.
            let unit = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
            RetouchPoint {
                x: unit(to_frac(x, lin.w)),
                y: unit(to_frac(y, lin.h)),
            }
        })
    }

    /// Where a heal or clone spot at (`x`, `y`) with radius `r` should copy from: `retouch::suggest_source` on the decode,
    /// without the photo's other spots.
    pub fn retouch_source(
        &self,
        session: SessionId,
        doc: &EditDoc,
        x: f64,
        y: f64,
        r: f64,
    ) -> Result<RetouchSource, PreviewError> {
        // The rules of a stored spot, before anything is read (`x`, `y` stand in for the source).
        EditDoc::default().add_spot(Spot {
            kind: SpotKind::Heal,
            x,
            y,
            r,
            feather: 0.0,
            sx: Some(x),
            sy: Some(y),
        })?;
        self.mapped(session, doc, false, |_, dec, _| {
            let lin = &dec.lin;
            let (sx, sy) = crate::retouch::suggest_source(&lin.px, lin.w, lin.h, x, y, r);
            RetouchSource { sx, sy }
        })
    }

    /// `retouch_source` for the file at `path`, decoded in a temporary session that is closed on return.
    pub fn retouch_source_path(
        &self,
        path: &Path,
        doc: &EditDoc,
        x: f64,
        y: f64,
        r: f64,
    ) -> Result<RetouchSource, PreviewError> {
        resolve_doc(doc)?;
        let id = self.open(path)?;
        let res = self.retouch_source(id, doc, x, y, r);
        self.close(id);
        res
    }

    /// Where `doc`'s spots lie on the shown frame, in list order (`uncropped` as in `DocRequest`).
    pub fn retouch_marks(
        &self,
        session: SessionId,
        doc: &EditDoc,
        uncropped: bool,
    ) -> Result<RetouchMarks, PreviewError> {
        self.mapped(session, doc, uncropped, |m, dec, (ow, oh)| {
            let lin = &dec.lin;
            // Past a strong perspective's horizon there is no place: well off the frame instead of a NaN.
            let place = |x: f32, y: f32| {
                let (px, py) = m.unmap(x, y);
                if px.is_finite() && py.is_finite() {
                    (px, py)
                } else {
                    (-(ow as f32), -(oh as f32))
                }
            };
            let marks = doc.spots().iter().map(|s| {
                let (x, y) = (to_px(s.x, lin.w), to_px(s.y, lin.h));
                let (cx, cy) = place(x, y);
                let r = (s.r * lin.w as f64) as f32;
                let ((ax, ay), (bx, by)) = (place(x + r, y), place(x, y + r));
                // The lens and perspective make the circle an ellipse: the ring is the circle with its area.
                // shortcut: still a circle, up to about 30 % off along one axis at the strongest distortion; return
                // the ellipse if spots near the edge are hard to place.
                let area = (ax - cx) * (by - cy) - (ay - cy) * (bx - cx);
                let source =
                    s.sx.zip(s.sy)
                        .map(|(sx, sy)| place(to_px(sx, lin.w), to_px(sy, lin.h)));
                RetouchMark {
                    u: to_frac(cx, ow),
                    v: to_frac(cy, oh),
                    r: f64::from(area.abs().sqrt()) / ow as f64,
                    su: source.map(|(x, _)| to_frac(x, ow)),
                    sv: source.map(|(_, y)| to_frac(y, oh)),
                }
            });
            RetouchMarks {
                marks: marks.collect(),
                ow: ow as u32,
                oh: oh as u32,
            }
        })
    }

    /// Runs `f` with the stage-5 mapper of `doc` at full size, the session's decode and the output size.
    fn mapped<T>(
        &self,
        session: SessionId,
        doc: &EditDoc,
        uncropped: bool,
        f: impl FnOnce(&Mapper, &Decoded, (usize, usize)) -> T,
    ) -> Result<T, PreviewError> {
        let (_, mut p) = resolve_doc(doc)?;
        p.geometry.uncropped = uncropped;
        let sess = self.session(session)?;
        let _work = lock(&sess.work);
        let dec = self.decoded(&sess)?;
        let lin = &dec.lin;
        let full = (lin.w, lin.h);
        let knots = lens_knots(lin, &p);
        let mapper = Mapper::new(&p.geometry, lin.orientation, knots.as_deref(), full);
        let out = geometry::output_size(&p.geometry, lin.orientation, full);
        Ok(f(&mapper, &dec, out))
    }

    /// Face boxes `[x0, y0, x1, y1]` in 0..1 of the photo as `doc` renders it (the space of a
    /// frame's `View.center`), largest first, at most 12 (S03 §3.1). Detection runs on a `Fit`
    /// frame of about 1024 px. Without the `clip` feature, or when the detector cannot load or
    /// run, the list is empty, never an error; an unknown session gives `E_PREVIEW_SESSION`.
    pub fn faces(&self, session: SessionId, doc: &EditDoc) -> Result<Vec<[f64; 4]>, PreviewError> {
        self.session(session)?;
        #[cfg(not(feature = "clip"))]
        {
            let _ = doc;
            Ok(Vec::new())
        }
        #[cfg(feature = "clip")]
        {
            let view = ExplainView::Fit { w: 1024, h: 1024 };
            let f = self.explain_doc(session, 0, doc, view)?;
            let rgb: Vec<u8> = f
                .rgba
                .chunks_exact(4)
                .flat_map(|p| p.iter().take(3).copied())
                .collect();
            let Some(img) = image::RgbImage::from_raw(f.width, f.height, rgb) else {
                return Ok(Vec::new());
            };
            // Borrowed from the shared pool after the render, as cull does (lock order: decode, then models).
            let Ok(mut det) = crate::mem::DETECTORS.get(crate::faces::Detectors::load) else {
                return Ok(Vec::new());
            };
            let Ok(found) = det.faces(&img) else {
                return Ok(Vec::new());
            };
            let mut boxes: Vec<[f64; 4]> = found.iter().map(|f| f.bbox.map(f64::from)).collect();
            let area = |b: &[f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
            boxes.sort_by(|a, b| area(b).total_cmp(&area(a)));
            boxes.truncate(12);
            Ok(boxes)
        }
    }

    /// The camera's embedded JPEG of the session's RAW, upright, as a `Main` frame of that
    /// session with `request_id` 0 and `embedded: true` (S03 §2.22); `None` when the photo is not
    /// a RAW, has none, or the session is unknown. Reads only the embedded preview, not the RAW.
    pub fn embedded(&self, session: SessionId) -> Option<Frame> {
        use rawler::decoders::RawDecodeParams;
        use rawler::rawsource::RawSource;
        let t0 = Instant::now();
        let sess = self.session(session).ok()?;
        let (path, _) = sess.source.as_ref()?;
        let path = path.as_path();
        if render::is_raster(path) {
            return None;
        }
        let img = render::guard(|| {
            let src = RawSource::new(path).map_err(|e| RenderError::Io(e.to_string()))?;
            let dec = rawler::get_decoder(&src).map_err(|_| RenderError::DecodeUnsupported)?;
            let params = RawDecodeParams::default();
            let o = dec
                .raw_metadata(&src, &params)
                .ok()
                .and_then(|m| m.exif.orientation)
                .unwrap_or(1);
            let p = dec
                .preview_image(&src, &params)
                .ok()
                .flatten()
                .ok_or(RenderError::DecodeUnsupported)?;
            Ok(match o {
                3 => p.rotate180(),
                6 => p.rotate90(),
                8 => p.rotate270(),
                _ => p,
            })
        })
        .ok()?;
        let rgb = img.into_rgb8();
        let (w, h) = (rgb.width() as usize, rgb.height() as usize);
        let mut px = Vec::with_capacity(w * h * 4 + FRAME_HEADER);
        px.extend(rgb.pixels().flat_map(|p| {
            let [r, g, b] = p.0;
            [r, g, b, 255]
        }));
        let mut f = frame(Rgba { px, w, h }, self.backend());
        f.embedded = true;
        Some(f.done(0, session, FrameKind::Main, t0))
    }

    /// Render `target` of the session with `p` and `look`; returns the 8-bit frame and its backend.
    fn draw(
        &self,
        sess: &Session,
        p: &Params,
        look: Option<&Look>,
        target: Target,
        explain: bool,
        before: bool,
    ) -> Result<(Rgba, Backend), PreviewError> {
        let (img, backend, _) = self.draw_masks(sess, p, look, target, explain, before, None)?;
        Ok((img, backend))
    }

    /// `draw`, with what it left out and, for `show_mask`, the weights of mask `show`.
    #[allow(clippy::too_many_arguments)]
    fn draw_masks(
        &self,
        sess: &Session,
        p: &Params,
        look: Option<&Look>,
        target: Target,
        explain: bool,
        before: bool,
        show: Option<usize>,
    ) -> Result<(Rgba, Backend, MaskInfo), PreviewError> {
        if let Some(l) = look {
            if l.preset.lut.is_some() && l.lut.is_none() {
                return Err(RenderError::LutMissing(l.preset.key()).into());
            }
        }
        let _gate = self.gate.read().unwrap_or_else(|p| p.into_inner());
        let people = p.subject_lift != 0.0
            || p.local
                .iter()
                .enumerate()
                .any(|(i, m)| local::needs_people(m) || (show == Some(i) && local::has_people(m)));
        {
            // The models run without `work`, so that clicks, marks and the crop frame of this photo do not wait for them.
            let dec = {
                let _work = lock(&sess.work);
                self.decoded(sess)?
            };
            dec.auto_ev(CamWb::new(&dec.lin, p.wb_preset).as_ref());
            if people && dec.people.get().is_none() && subject::available() {
                dec.people();
            }
        }
        let _work = lock(&sess.work);
        let dec = self.decoded(sess)?;
        let mut p = p.clone();
        p.wb_cam = CamWb::new(&dec.lin, p.wb_preset);
        let measured = dec.measured_at(p.wb_cam.as_ref());
        p.wb_auto = measured.gains(p.auto_wb);
        if p.nr_luma > 0.0 || p.nr_color > 0.0 {
            let lin = &dec.lin;
            p.nr_sigma = Some(
                *dec.nr_sigma
                    .get_or_init(|| render::nr_sigma(&lin.px, lin.w, lin.h)),
            );
        }
        if p.dehaze > 0.0 {
            p.haze = dec.haze_at(p.wb_cam.as_ref());
        }
        // Non-RAW: no auto exposure and no target (S02 §2.10), as export.
        let auto_ev = if dec.lin.raw {
            dec.auto_ev(p.wb_cam.as_ref()) + p.exposure_target_ev
        } else {
            0.0
        };
        let people = if !people {
            None
        } else if dec.people.get().is_none() && !subject::available() {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| eprintln!("preview: no subject model; no lift and no people mask"));
            None
        } else {
            dec.people()
        };
        let mask = people
            .filter(|_| p.subject_lift != 0.0)
            .map(|f| dec.lift.get_or_init(|| render::lift_mask(f)).as_slice());
        // A "before" frame has no masks, but the photo still does: their grids stay for the next one.
        let masks = if before && p.local.is_empty() {
            local::Layers::default()
        } else {
            let lin = &dec.lin;
            let mut kept = lock(&dec.masks);
            let from = (lin.px.as_slice(), lin.w, lin.h);
            let l = kept.layers(&p.local, show, from, dec.seen_ev(), people);
            dec.mask_bytes.store(kept.bytes(), Ordering::SeqCst);
            l
        };
        p.local_layers = masks.on;
        let cpu_only = explain || matches!(target, Target::Crop(..));
        let gpu_on = matches!(self.backend(), Backend::Gpu { .. }) && !cpu_only;
        let fit = matches!(
            target,
            Target::View {
                view: View {
                    zoom: Zoom::Fit,
                    ..
                },
                dragging: false,
            }
        );
        // A "before" frame has no spots, but the photo still does: its retouched copy and levels stay for the next one.
        let hold = before && p.retouch.is_empty() && lock(&dec.patched).is_some();
        let keep = !cpu_only && !matches!(target, Target::Whole(_)) && !hold;
        let job = Job {
            pl: plan(&dec.lin, &p, target, !gpu_on),
            subject: mask.map(|m| (m, p.subject_lift)),
            lut: look.and_then(|l| {
                let lr = l.preset.lut.as_ref().map_or("", |r| r.file.as_str());
                l.lut
                    .as_ref()
                    .map(|t| (format!("{}|{lr}", l.preset.key()), t))
            }),
            auto_ev,
            seed: sess.seed,
            base: base_key(&p.retouch, p.wb_cam.is_some()),
            patched: if hold {
                None
            } else {
                dec.retouched(&p.retouch, p.wb_cam.is_some())?
            },
            fit,
            cpu_only,
            keep,
            p,
        };
        let out = self.develop(&dec, &job);
        let shown = masks
            .shown
            .map(|g| frame_weights(&g, &dec.lin, &job.p, &job.pl));
        // After the develop, so no `levels` lock is held (lock order: `held`, then `levels`).
        self.trim_held(sess.id);
        let (img, backend) = out?;
        let skipped = masks.skipped;
        Ok((img, backend, MaskInfo { skipped, shown }))
    }

    /// Stages 2–5 of `job.pl.grow`: the frame, on the GPU when there is one.
    fn develop(&self, dec: &Decoded, j: &Job) -> Result<(Rgba, Backend), PreviewError> {
        *lock(&self.last_rect) = (j.pl.grow.w, j.pl.grow.h);
        #[cfg(feature = "gpu")]
        if let Some(out) = self.develop_gpu(dec, j)? {
            return Ok(out);
        }
        let (g, (lw, lh)) = (j.pl.grow, j.pl.level);
        let px = region(dec, j)?;
        let f = render::develop_owned(
            px,
            g.w,
            g.h,
            ((g.x as u32, g.y as u32), (lw as u32, lh as u32)),
            j.auto_ev,
            &j.p,
            j.lut.as_ref().map(|l| l.1),
            j.seed,
            j.subject,
            j.pl.s,
            dec.lin.fades(),
        );
        let backend = match self.backend() {
            // ponytail: a rectangle above the adapter's texture limit or `gpu_cap` renders on the
            // CPU for that frame only; S03 §3.5's "largest s that fits" is the upgrade (Phase 3,
            // S03-A18).
            Backend::Gpu { .. } if j.cpu_only => cpu("explain"),
            Backend::Gpu { .. } => cpu("texture limit"),
            b => b,
        };
        let img = if j.pl.resample {
            let map = source_map(&dec.lin, &j.p, &j.pl);
            let fr = j.pl.frame;
            let mut img = rgba8(&resample(&f, g, &map, (fr.w, fr.h)));
            if j.p.geometry.uncropped {
                for (px, m) in img.px.chunks_exact_mut(4).zip(&map) {
                    if m[0] == OUTSIDE {
                        px.fill(0);
                    }
                }
            }
            img
        } else {
            trim(rgba8(&f), j)
        };
        Ok((img, backend))
    }

    #[cfg(feature = "gpu")]
    fn develop_gpu(&self, dec: &Decoded, j: &Job) -> Result<Option<(Rgba, Backend)>, PreviewError> {
        if j.cpu_only || (j.p.clarity != 0.0 && j.p.clarity_edge_aware) {
            return Ok(None);
        }
        let mut slot = lock(&self.gpu);
        let Some(g) = slot.as_mut() else {
            return Ok(None);
        };
        let (r, (lw, lh)) = (j.pl.grow, j.pl.level);
        let fr = j.pl.frame;
        if !g.fits(r.w, r.h)
            || !g.fits(fr.w, fr.h)
            || (r.w * r.h) as u64 > self.gpu_cap.load(Ordering::SeqCst)
        {
            eprintln!(
                "preview: {}×{} exceeds the GPU limit; this frame on the CPU",
                r.w, r.h
            );
            return Ok(None);
        }
        let key = (dec.gen, j.base, [lw, lh, r.x, r.y, r.w, r.h]);
        if !g.has(&key) {
            let px = region(dec, j)?;
            g.upload(key, &px, r.w, r.h);
            self.uploads.fetch_add(1, Ordering::SeqCst);
        }
        let clarity_r = if j.p.clarity != 0.0 {
            (lw.min(lh) / 150).max(2)
        } else {
            0
        };
        let cells = (j.p.grain_amount > 0.0).then(|| {
            let size = render::grain_cell(j.p.grain_size, j.pl.s);
            (grain_cells(r.x, r.w, size), grain_cells(r.y, r.h, size))
        });
        let curves = gpu::CurveTex::new(&j.p.curves_preset, &j.p.curves_photo);
        let layers = g.set_layers(dec.gen, &j.p.local_layers);
        let uni = gpu::Uni::new(&gpu::UniIn {
            p: &j.p,
            auto_ev: j.auto_ev,
            subject_ev: j.subject.map(|s| s.1),
            origin: (r.x, r.y),
            full: (lw, lh),
            size: (r.w, r.h),
            clarity_r,
            lut: j.lut.as_ref().map(|l| l.1),
            seed: j.seed,
            scale: j.pl.s,
            curves: curves.as_ref(),
            desat: dec.lin.fades(),
            layers: &layers,
        });
        let cells = cells.as_ref().map(|(x, y)| (x.as_slice(), y.as_slice()));
        let lut = j.lut.as_ref().map(|(k, l)| (k.as_str(), *l));
        // Stage 5: the map of source positions, built once per (decode, level, frame, geometry).
        let geo =
            j.pl.resample
                .then(|| map_key(dec.gen, &dec.lin, &j.p, &j.pl));
        if let Some(k) = geo.as_ref().filter(|k| !g.has_map(k)) {
            g.set_map(k.clone(), (fr.w, fr.h), &source_map(&dec.lin, &j.p, &j.pl));
        }
        let drawn = g.draw(&gpu::Draw {
            key: &key,
            u: &uni,
            lut,
            mask: j.subject.map(|s| (dec.gen, s.0)),
            haze: j
                .p
                .haze
                .as_ref()
                .filter(|_| j.p.dehaze > 0.0)
                .map(|m| (dec.gen, m)),
            cells,
            curves: curves.as_ref(),
            geo: geo.as_ref(),
        });
        self.gpu_bytes.store(g.bytes(), Ordering::SeqCst);
        match drawn {
            Ok(mut px) => {
                // The shader writes alpha 1.0; set it anyway, as the CPU path does. Not in the
                // uncropped mode, where alpha 0 marks the pixels off the picture.
                if !(j.pl.resample && j.p.geometry.uncropped) {
                    for a in px.iter_mut().skip(3).step_by(4) {
                        *a = 255;
                    }
                }
                let backend = Backend::Gpu {
                    adapter: g.name().to_string(),
                };
                let (w, h) = if j.pl.resample {
                    (fr.w, fr.h)
                } else {
                    (r.w, r.h)
                };
                if px.len() != w * h * 4 {
                    return Ok(None);
                }
                let img = Rgba { px, w, h };
                Ok(Some(if j.pl.resample {
                    (img, backend)
                } else {
                    (trim(img, j), backend)
                }))
            }
            Err(gpu::GpuLost) => {
                // S03 §2.4: this frame and every later one on the CPU, one notice.
                eprintln!("preview: GPU failure; the CPU path renders until restart");
                *slot = None;
                self.gpu_bytes.store(0, Ordering::SeqCst);
                *lock(&self.backend) = cpu("gpu lost");
                self.notice.store(true, Ordering::SeqCst);
                Ok(None)
            }
        }
    }
}

#[cfg(feature = "gpu")]
/// The grain cell index of the `n` pixels from `o`: the CPU's `(x as f32 / size) as u32` (S02 §3.6),
/// which the GPU reads from a texture and never computes.
fn grain_cells(o: usize, n: usize, size: f32) -> Vec<u32> {
    (o..o + n).map(|x| (x as f32 / size) as u32).collect()
}

/// What a frame says of the masks: those left out, and the weights to tint, one per pixel.
struct MaskInfo {
    skipped: Vec<Skipped>,
    shown: Option<Vec<f32>>,
}

/// An 8-bit RGBA image row-major, `w·h·4` bytes with [`FRAME_HEADER`] spare capacity.
struct Rgba {
    px: Vec<u8>,
    w: usize,
    h: usize,
}

/// `render::quantize8`'s bytes with alpha 255, straight into a frame-sized buffer.
fn rgba8(f: &Frame32) -> Rgba {
    let mut px = Vec::with_capacity(f.w * f.h * 4 + FRAME_HEADER);
    px.extend(f.px.iter().flat_map(|v| {
        let [r, g, b] = v.map(render::to_u8);
        [r, g, b, 255]
    }));
    Rgba { px, w: f.w, h: f.h }
}

/// `job.pl.need` out of the developed `job.pl.grow` image, cropped in place.
fn trim(img: Rgba, j: &Job) -> Rgba {
    let (g, n) = (j.pl.grow, j.pl.need);
    debug_assert!(
        g.w == img.w && g.h == img.h && n.x >= g.x && n.y >= g.y,
        "need within grow"
    );
    debug_assert!(n.x + n.w <= g.x + g.w && n.y + n.h <= g.y + g.h);
    let Rgba { mut px, .. } = img;
    let row = n.w * 4;
    // Each source row starts at or after its destination, so rows copied in order never
    // overwrite one still to be read.
    for y in 0..n.h {
        let src = ((n.y - g.y + y) * g.w + (n.x - g.x)) * 4;
        px.copy_within(src..src + row, y * row);
    }
    px.truncate(n.h * row);
    Rgba { px, w: n.w, h: n.h }
}

/// `doc` with its preset replaced by the installed `preset_id` at strength 1.0.
fn with_preset(doc: &EditDoc, preset_id: &str) -> Result<EditDoc, EditError> {
    let installed = crate::presets::find(preset_id).map_err(|_| EditError::PresetMissing {
        r#ref: preset_id.to_string(),
    })?;
    Ok(EditDoc {
        preset: Some(installed.preset.key()),
        strength: Some(1.0),
        ..doc.clone()
    })
}

fn frame(img: Rgba, backend: Backend) -> Frame {
    Frame {
        request_id: 0,
        session: SessionId(0),
        kind: FrameKind::Main,
        width: img.w as u32,
        height: img.h as u32,
        rgba: img.px,
        backend,
        ms: 0.0,
        embedded: false,
        skipped_masks: Vec::new(),
    }
}

impl Frame {
    fn done(mut self, request_id: u64, session: SessionId, kind: FrameKind, t0: Instant) -> Self {
        self.request_id = request_id;
        self.session = session;
        self.kind = kind;
        self.ms = t0.elapsed().as_secs_f32() * 1e3;
        self
    }
}

#[cfg(test)]
mod explain_tests {
    use super::*;

    #[test]
    fn s12_a16_max_channel_diff() {
        assert_eq!(
            max_channel_diff(&[10, 10, 10, 255], &[12, 8, 10, 0]),
            Some(2)
        );
        assert_eq!(
            max_channel_diff(&[10, 10, 10, 255], &[13, 10, 10, 255]),
            Some(3)
        );
        assert_eq!(max_channel_diff(&[0; 4], &[0; 8]), None);
    }

    #[test]
    fn focus_map_doc_distinguishes_sharp_and_blurred_halves() {
        let (w, h) = (512usize, 384usize);
        let mut sharp = vec![0.0f32; w * h];
        for (idx, v) in sharp.iter_mut().enumerate() {
            let (x, y) = (idx % w, idx / w);
            *v = if ((x / 8) + (y / 8)) % 2 == 0 {
                0.7
            } else {
                0.05
            };
        }
        let mut blurred = sharp.clone();
        let mut tmp = vec![0.0f32; w * h];
        for _ in 0..6 {
            for y in 0..h {
                for x in 0..w {
                    let mut sum = 0.0f32;
                    let mut n = 0.0f32;
                    for dy in -2i32..=2 {
                        let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                        for dx in -2i32..=2 {
                            let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                            sum += blurred.get(yy * w + xx).copied().unwrap_or(0.0);
                            n += 1.0;
                        }
                    }
                    if let Some(o) = tmp.get_mut(y * w + x) {
                        *o = sum / n;
                    }
                }
            }
            std::mem::swap(&mut blurred, &mut tmp);
        }
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let v = if x < w / 2 {
                    sharp.get(y * w + x).copied().unwrap_or(0.0)
                } else {
                    blurred.get(y * w + x).copied().unwrap_or(0.0)
                };
                px.push([v, v, v]);
            }
        }
        let eng = Engine::new(false);
        let sess = eng
            .open_linear(Linear {
                px,
                w,
                h,
                orientation: 1,
                raw: false,
                knots: None,
                cam: None,
            })
            .unwrap_or(SessionId(0));
        let map = eng.focus_map_doc(sess, &EditDoc::default());
        assert!(map.is_ok(), "{map:?}");
        let Ok(map) = map else { return };
        // 512 × 384 in 2 px cells: edges are marked in the sharp half and nowhere in the blurred one.
        assert_eq!((map.cols, map.rows), (256, 192));
        let cols = map.cols as usize;
        let marked = |from: usize, to: usize| {
            map.scores
                .iter()
                .enumerate()
                .filter(|(i, s)| (from..to).contains(&(i % cols)) && **s >= map.sharp)
                .count()
        };
        assert!(
            marked(0, cols / 2 - 8) > 500,
            "sharp half: {}",
            marked(0, cols / 2 - 8)
        );
        assert_eq!(marked(cols / 2 + 8, cols), 0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod retouch_tests {
    use super::*;

    const W: usize = 1200;
    const H: usize = 800;

    fn session(e: &Engine, orientation: u16, knots: Option<Vec<f32>>) -> SessionId {
        let px = (0..W * H)
            .map(|i| {
                let (x, y) = (i % W, i / W);
                let v = 0.1 + 0.4 * x as f32 / W as f32;
                if (590..610).contains(&x) && (390..410).contains(&y) {
                    [0.9, 0.0, 0.0]
                } else {
                    [v, v, v]
                }
            })
            .collect();
        e.open_linear(Linear {
            px,
            w: W,
            h: H,
            orientation,
            raw: true,
            knots,
            cam: Some(render::CamColor {
                xyz2cam: rawler::imgop::xyz::SRGB_TO_XYZ_D65,
                wb: [2.0, 1.0, 1.5],
                top: [1.0; 3],
            }),
        })
        .unwrap()
    }

    /// The plain look, so a frame shows the retouch and nothing else.
    fn doc(spots: &[Spot]) -> EditDoc {
        let mut d = EditDoc::default();
        for s in spots {
            d.add_spot(s.clone()).unwrap();
        }
        d
    }

    fn spot() -> Spot {
        Spot {
            kind: SpotKind::Heal,
            x: 0.5,
            y: 0.5,
            r: 0.03,
            feather: 0.3,
            sx: Some(0.5),
            sy: Some(0.7),
        }
    }

    fn render(e: &Engine, s: SessionId, id: u64, doc: &EditDoc, zoom: Zoom) -> Frame {
        let view = View {
            zoom,
            center: (0.5, 0.5),
            viewport: (600, 400),
        };
        e.render_doc(
            s,
            &DocRequest {
                request_id: id,
                doc: doc.clone(),
                view,
                before: false,
                clip_highlights: false,
                clip_shadows: false,
                dragging: false,
                uncropped: false,
                show_mask: None,
                show_tones: None,
                tones_before_curve: false,
            },
        )
        .unwrap()
    }

    /// A spot changes the frame at its place only, in every path of `region`; without it the frame is a fresh one.
    #[test]
    fn preview_retouch_spot_shows_and_its_level_is_not_reused() {
        let (plain, healed) = (doc(&[]), doc(&[spot()]));
        for zoom in [Zoom::Fit, Zoom::Ratio(0.8), Zoom::Ratio(1.0)] {
            let e = Engine::new(false);
            let s = session(&e, 1, None);
            let held = || lock(&e.held)[0].1.bytes();
            let with = render(&e, s, 1, &healed, zoom);
            assert_eq!(e.levels(s).is_empty(), zoom == Zoom::Ratio(1.0));
            let bytes = held();
            let without = render(&e, s, 2, &plain, zoom);
            assert_eq!(bytes - held(), (W * H * 12) as u64, "the copy is dropped");
            let fresh = Engine::new(false);
            let fs = session(&fresh, 1, None);
            assert_eq!(render(&fresh, fs, 1, &plain, zoom).rgba, without.rgba);

            let (w, h) = (with.width as usize, with.height as usize);
            // The spot's radius on the frame; its centre is the frame's.
            let r = 0.03
                * match zoom {
                    Zoom::Ratio(z) => W as f32 * z,
                    _ => w as f32,
                };
            let mut inside = 0;
            for (i, (a, b)) in with
                .rgba
                .chunks_exact(4)
                .zip(without.rgba.chunks_exact(4))
                .enumerate()
            {
                let d = ((i % w) as f32 + 0.5 - w as f32 / 2.0)
                    .hypot((i / w) as f32 + 0.5 - h as f32 / 2.0);
                if a != b {
                    assert!(
                        d < r + 2.0,
                        "{zoom:?}: pixel {i} changed, {d} from the spot"
                    );
                    inside += 1;
                }
            }
            assert!(inside > 50, "{zoom:?}: {inside}");
            // The red square is gone.
            let mid = (h / 2 * w + w / 2) * 4;
            let red = |f: &Frame| i32::from(f.rgba[mid]) - i32::from(f.rgba[mid + 1]);
            assert!(
                red(&without) > 20 && red(&with).abs() <= 3,
                "{zoom:?}: {:?} {:?}",
                &without.rgba[mid..mid + 4],
                &with.rgba[mid..mid + 4]
            );
            // An edited spot is not served the old level either.
            let mut moved = spot();
            moved.x = 0.45;
            assert_ne!(render(&e, s, 3, &doc(&[moved]), zoom).rgba, with.rgba);
        }
    }

    /// Hold-before shows the photo without its spots and keeps the retouched copy and levels for the release.
    #[test]
    fn preview_retouch_survives_hold_before() {
        let e = Engine::new(false);
        let s = session(&e, 1, None);
        let healed = doc(&[spot()]);
        let with = render(&e, s, 1, &healed, Zoom::Fit);
        let copy = || {
            let slot = lock(&lock(&e.held)[0].1.patched).clone();
            slot.map(|(_, px)| px)
        };
        let level = || lock(&lock(&e.held)[0].1.levels)[0].px.clone();
        let (copy0, level0) = (copy().unwrap(), level());
        let view = View {
            zoom: Zoom::Fit,
            center: (0.5, 0.5),
            viewport: (600, 400),
        };
        let before = e
            .render_doc(
                s,
                &DocRequest {
                    request_id: 2,
                    doc: healed.clone(),
                    view,
                    before: true,
                    clip_highlights: false,
                    clip_shadows: false,
                    dragging: false,
                    uncropped: false,
                    show_mask: None,
                    show_tones: None,
                    tones_before_curve: false,
                },
            )
            .unwrap();
        assert!(Arc::ptr_eq(&copy0, &copy().unwrap()) && Arc::ptr_eq(&level0, &level()));
        let fresh = Engine::new(false);
        let fs = session(&fresh, 1, None);
        let plain = render(&fresh, fs, 1, &edit::before_doc(&healed), Zoom::Fit);
        assert_eq!(before.rgba, plain.rgba);
        assert_eq!(render(&e, s, 3, &healed, Zoom::Fit).rgba, with.rgba);
    }

    /// Noise and haze are measured on the unpatched pixels in both paths, so preview and export agree.
    #[test]
    fn preview_retouch_equals_export() {
        let mut d = doc(&[spot()]);
        d.set("detail.nr.luma", "40").unwrap();
        d.set("detail.dehaze", "30").unwrap();
        d.set("optics.distortion", "false").unwrap();
        d.set("optics.distortion_amount", "35").unwrap();
        let e = Engine::new(false);
        let s = session(&e, 1, Some(vec![1.0, 0.98, 0.93]));
        let shown = e
            .explain_doc(s, 1, &d, ExplainView::Crop1to1 { w: 1200, h: 800 })
            .unwrap();
        let lin = lock(&e.held)[0].1.lin.clone();
        let (look, _) = edit::to_v1(&d).unwrap();
        let (f, _) = render::frame_from_linear(lin, &look, &d, SEED);
        let img = rgba8(&f);
        assert_eq!(
            (img.w, img.h),
            (shown.width as usize, shown.height as usize)
        );
        assert!(max_channel_diff(&img.px, &shown.rgba).unwrap() <= 1);
    }

    /// A click maps to the decoded frame and its mark maps back to the click, lens, turn and crop included.
    #[test]
    fn preview_retouch_point_and_marks_are_inverse() {
        let e = Engine::new(false);
        let s = session(&e, 6, Some(vec![1.0, 0.98, 0.93]));
        let mut d = doc(&[]);
        for (k, v) in [
            ("geometry.straighten", "4"),
            ("geometry.rotate", "90"),
            ("geometry.crop", "0.1,0.2,0.7,0.6"),
        ] {
            d.set(k, v).unwrap();
        }
        for uncropped in [false, true] {
            let p = e.retouch_point(s, &d, 0.4, 0.3, uncropped).unwrap();
            let src = e.retouch_source(s, &d, p.x, p.y, 0.02).unwrap();
            let mut with = d.clone();
            with.add_spot(Spot {
                x: p.x,
                y: p.y,
                r: 0.02,
                sx: Some(src.sx),
                sy: Some(src.sy),
                ..spot()
            })
            .unwrap();
            let m = e.retouch_marks(s, &with, uncropped).unwrap();
            let mark = m.marks[0];
            assert!((mark.u - 0.4).abs() * f64::from(m.ow) < 0.5, "{mark:?}");
            assert!((mark.v - 0.3).abs() * f64::from(m.oh) < 0.5, "{mark:?}");
            // The lens stretches the circle a little.
            let r = mark.r * f64::from(m.ow);
            assert!((r / (0.02 * W as f64) - 1.0).abs() < 0.15, "{r}");
            assert!(mark.su.is_some() && mark.sv.is_some());
        }
        // Off the picture: the nearest place on it, never a NaN.
        let p = e.retouch_point(s, &d, 0.0, 0.0, true).unwrap();
        assert!((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y));
        assert!(e.retouch_source(s, &d, 0.5, 0.5, 0.5).is_err());
    }

    /// S03-A59: a place of the decoded frame is where its mark says while the manual distortion changes, with and
    /// without a camera's knots and a crop; a click there and the white balance picker find the same place.
    #[test]
    fn s03_a59_places_follow_the_manual_distortion() {
        // A patch far from the centre, where the lens moves it.
        let (x, y) = (300usize, 220usize);
        let px = (0..W * H).map(|i| {
            if (i % W).abs_diff(x) <= 6 && (i / W).abs_diff(y) <= 6 {
                [0.5, 0.4, 0.3]
            } else {
                [0.02, 0.02, 0.05]
            }
        });
        let px: Vec<_> = px.collect();
        let place = Spot {
            x: to_frac(x as f32, W),
            y: to_frac(y as f32, H),
            r: 0.01,
            ..spot()
        };
        let mut seen = Vec::new();
        for knots in [None, Some(vec![1.0, 0.98, 0.93])] {
            let e = Engine::new(false);
            let s = e
                .open_linear(Linear {
                    px: px.clone(),
                    w: W,
                    h: H,
                    orientation: 1,
                    raw: false,
                    knots,
                    cam: None,
                })
                .unwrap();
            let mut white = None;
            for (amount, crop) in ["-100", "-40", "0", "40", "100"]
                .into_iter()
                .flat_map(|a| [(a, "0,0,1,1"), (a, "0.1,0.1,0.6,0.7")])
            {
                let mut d = doc(&[]);
                d.set("optics.distortion_amount", amount).unwrap();
                d.set("geometry.crop", crop).unwrap();
                let mut with = d.clone();
                with.add_spot(place.clone()).unwrap();
                let m = e.retouch_marks(s, &with, false).unwrap();
                let (u, v) = (m.marks[0].u, m.marks[0].v);

                let f = e
                    .explain_doc(s, 1, &d, ExplainView::Crop1to1 { w: m.ow, h: m.oh })
                    .unwrap();
                let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
                for (i, p) in f.rgba.chunks_exact(4).enumerate() {
                    if p[0] > 110 {
                        n += 1.0;
                        sx += (i % f.width as usize) as f64;
                        sy += (i / f.width as usize) as f64;
                    }
                }
                let what = format!("{amount} {crop}");
                let at = (u * f64::from(m.ow) - 0.5, v * f64::from(m.oh) - 0.5);
                let off = (sx / n - at.0).hypot(sy / n - at.1);
                assert!(off < 1.0, "{what}: the patch is {off} px from its mark");

                let back = e.retouch_point(s, &d, u, v, false).unwrap();
                let off = ((back.x - place.x) * W as f64).hypot((back.y - place.y) * H as f64);
                assert!(off < 0.5, "{what}: {off}");
                let got = e.pick_white(s, &d, u as f32, v as f32).unwrap();
                assert_eq!(got, *white.get_or_insert(got), "{what}");
                seen.push(u);
            }
        }
        assert!((seen[0] - seen[8]).abs() * W as f64 > 20.0, "{seen:?}");

        // The ring has the area the spot covers, wherever round the centre it lies.
        let e = Engine::new(false);
        let s = session(&e, 1, None);
        for amount in ["-100", "0", "100"] {
            for (x, y) in [(1100.0f32, 400.0f32), (600.0, 60.0), (1000.0, 700.0)] {
                let mut d = doc(&[]);
                d.set("optics.distortion_amount", amount).unwrap();
                let mut with = d.clone();
                let at = Spot {
                    x: to_frac(x, W),
                    y: to_frac(y, H),
                    ..place.clone()
                };
                with.add_spot(at).unwrap();
                let m = e.retouch_marks(s, &with, false).unwrap();
                let inside = |m: &Mapper, _: &Decoded, (ow, oh): (usize, usize)| {
                    let spot = (0..ow * oh).filter(|i| {
                        let (px, py) = m.map((i % ow) as f32, (i / ow) as f32);
                        (px - x).hypot(py - y) <= 0.01 * W as f32
                    });
                    spot.count() as f64
                };
                let covered = e.mapped(s, &d, false, inside).unwrap();
                let ring = std::f64::consts::PI * (m.marks[0].r * f64::from(m.ow)).powi(2);
                let what = format!("{amount} {x},{y}: ring {ring}, spot {covered}");
                assert!((ring / covered - 1.0).abs() < 0.05, "{what}");
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod mask_tests {
    use super::*;
    use serde_json::json;

    /// S03-A66: a people mask, with a made-up answer of the model: the GPU against the CPU, "no person found" named,
    /// the grids counted while they are held, and kept over a "before" frame.
    #[test]
    fn s03_a66_people_masks_and_their_memory() {
        let (w, h) = (600usize, 400usize);
        let px = (0..w * h).map(|i| [0.05 + 0.3 * (i % w) as f32 / w as f32, 0.2, 0.15]);
        let lin = Linear {
            px: px.collect(),
            w,
            h,
            orientation: 1,
            raw: true,
            knots: None,
            cam: None,
        };
        let people = |raw_max| {
            let n = subject::REFINED;
            let inside = |i: usize| (n / 4..n / 2).contains(&(i % n)) && i / n > n / 3;
            People {
                px: (0..n * n).map(|i| f32::from(u8::from(inside(i)))).collect(),
                guide: vec![0.5; n * n],
                raw_max,
            }
        };
        let person = json!({ "parts": [{ "shape": { "subject": { "model": subject::MODEL_ID } } }],
            "adjust": { "exposure_ev": 1.5, "saturation": -50 } });
        let brush = json!({ "parts": [{ "shape": { "brush": { "strokes": [
            { "r": 0.1, "soft": 0.5, "pts": [500, 500, 3000, 3000] }, { "r": 0.1, "soft": 0.5, "pts": [3000, 500] }
        ] } } }], "range": { "luma": [0.1, 0.2, 0.8, 0.9] }, "adjust": { "exposure_ev": -1 } });
        let render = |e: &Engine, s, id, masks: serde_json::Value, before| {
            let doc = json!({ "v": 3, "ops": [{ "local": { "masks": masks } }] }).to_string();
            let edit::Loaded::Current(doc) = EditDoc::parse(&doc).unwrap() else {
                panic!("newer");
            };
            let view = View {
                zoom: Zoom::Fit,
                center: (0.5, 0.5),
                viewport: (600, 400),
            };
            let req = DocRequest {
                request_id: id,
                doc,
                view,
                before,
                clip_highlights: false,
                clip_shadows: false,
                dragging: false,
                uncropped: false,
                show_mask: None,
                show_tones: None,
                tones_before_curve: false,
            };
            e.render_doc(s, &req).unwrap()
        };
        let open = |e: &Engine, raw_max| {
            let s = e.open_linear(lin.clone()).unwrap();
            assert!(lock(&e.held)
                .last()
                .unwrap()
                .1
                .people
                .set(Some(people(raw_max)))
                .is_ok());
            s
        };
        let (cpu, any) = (Engine::new(false), Engine::new(true));
        let (c, g) = (open(&cpu, 0.99), open(&any, 0.99));
        let a = render(&cpu, c, 1, json!([person, brush]), false);
        let b = render(&any, g, 1, json!([person, brush]), false);
        assert!(a.skipped_masks.is_empty());
        assert!(max_channel_diff(&a.rgba, &b.rgba).unwrap() <= 2);
        let without = render(&cpu, c, 2, json!([brush]), false);
        assert!(max_channel_diff(&a.rgba, &without.rgba).unwrap() > 20);

        let held = |e: &Engine| lock(&e.held).last().unwrap().1.bytes();
        let decode = (w * h * 12) as u64;
        let cells = (w * h * 4) as u64;
        // The frame is at full size, so no level is kept: grid, brush without its newest stroke, tones, people.
        let found = (subject::REFINED * subject::REFINED * 4) as u64;
        assert_eq!(held(&cpu), decode + 5 * cells + found);
        assert_eq!(held(&any), decode + 6 * cells + found);
        render(&cpu, c, 3, json!([brush]), true);
        assert_eq!(held(&cpu), decode + 5 * cells + found);
        render(&cpu, c, 4, json!([]), false);
        assert_eq!(held(&cpu), decode + found);

        let nobody = open(&cpu, subject::FOUND_MIN - 0.01);
        let f = render(&cpu, nobody, 1, json!([person, brush]), false);
        let why = local::Skip::NoPerson;
        assert_eq!(f.skipped_masks, [Skipped { mask: 0, why }]);
        assert!(f.rgba == without.rgba);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod face_tests {
    use super::*;
    use serde_json::json;

    /// S03-A71: with a made-up answer of the face detector, the preview develops at the export's exposure, as shot and at a
    /// `wb_preset`, held back by the face, with the target and the slider on top. The masks' exposure is not held back.
    #[test]
    fn s03_a71_faces_hold_back_preview_and_export_alike() {
        let (w, h) = (300usize, 200usize);
        let face = [0.3f32, 0.2, 0.5, 0.5];
        let px = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let skin = (face[0]..face[2]).contains(&x) && (face[1]..face[3]).contains(&y);
            if skin {
                [0.2, 0.13, 0.09]
            } else {
                [0.02 + 0.02 * x, 0.03, 0.02]
            }
        });
        let lin = Linear {
            px: px.collect(),
            w,
            h,
            orientation: 1,
            raw: true,
            knots: None,
            cam: Some(render::CamColor {
                xyz2cam: [
                    [0.7374, -0.2389, -0.0551],
                    [-0.5435, 1.3162, 0.2519],
                    [-0.1006, 0.1795, 0.6552],
                ],
                wb: [2.6, 1.0, 1.8],
                top: [1.0; 3],
            }),
        };
        let e = Engine::new(false);
        let mut seen = Vec::new();
        for (i, wb) in ["as_shot", "tungsten"].into_iter().enumerate() {
            let doc =
                json!({ "v": 3, "ops": [{ "basic": { "wb_preset": wb, "exposure_ev": 0.3 } }] });
            let edit::Loaded::Current(doc) = EditDoc::parse(&doc.to_string()).unwrap() else {
                panic!("newer");
            };
            let (look, _) = resolve_doc(&doc).unwrap();
            for faces in [vec![face], vec![]] {
                let s = e.open_linear(lin.clone()).unwrap();
                let dec = lock(&e.held).last().unwrap().1.clone();
                dec.faces.set(faces.clone()).unwrap();
                let view = View {
                    zoom: Zoom::Fit,
                    center: (0.5, 0.5),
                    viewport: (600, 400),
                };
                let req = DocRequest {
                    request_id: 1,
                    doc: doc.clone(),
                    view,
                    before: false,
                    clip_highlights: false,
                    clip_shadows: false,
                    dragging: false,
                    uncropped: false,
                    show_mask: None,
                    show_tones: None,
                    tones_before_curve: false,
                };
                let f = e.render_doc(s, &req).unwrap();
                let st = render::stages_with(lin.clone(), &look, &doc, 0, |_, size, o, ev| {
                    assert_eq!((size, o, ev), ((w, h), 1, dec.seen_ev()));
                    faces.clone()
                });
                let want = render::quantize8(&st.frame);
                let rgb: Vec<u8> = f
                    .rgba
                    .chunks_exact(4)
                    .flat_map(|p| p[..3].to_vec())
                    .collect();
                assert!(max_channel_diff(&rgb, want.as_raw()).unwrap() <= 1, "{wb}");
                let p = edit::resolve(&look.preset, &doc);
                let cam = CamWb::new(&lin, p.wb_preset);
                let ev = dec.auto_ev(cam.as_ref());
                assert_eq!(st.info.auto_ev, ev + p.exposure_target_ev, "{wb}");
                let free = dec.measured_at(cam.as_ref()).auto_ev;
                assert_eq!(ev < free - 0.3, !faces.is_empty(), "{wb}: {ev} {free}");
                assert_eq!(dec.seen_ev(), render::auto_exposure_ev(&lin.px));
                seen.push(((i, faces.len()), ev));
            }
        }
        // The skin is measured at the balance in use.
        assert!((seen[0].1 - seen[2].1).abs() > 0.05, "{seen:?}");
    }
}
