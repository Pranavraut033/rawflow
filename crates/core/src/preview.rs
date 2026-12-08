// SPDX-License-Identifier: GPL-3.0-or-later
//! Preview engine (S03): decode once per photo, render the visible rectangle at display scale on
//! the GPU (feature `gpu`) or the CPU, latest request wins. Never exported: export, CLI and
//! goldens use S02's CPU reference.
//!
//! Phase 1 limits:
//! - ponytail: stage 5 runs on the 8-bit frame, not as one float resample through
//!   `geometry::output_to_source`. Orientation, rotate and crop are whole-pixel moves (exact);
//!   straighten goes through v1 `apply_geometry` on the whole scaled image, for both backends.
//!   Upgrade: S02 §3.13 `output_to_source` with the float stage 5 (Phase 2).
//! - ponytail: lens distortion is not applied in the preview (S02 §3.13 `lens::max_shift` and the
//!   float stage 5 bring it, Phase 2).
//! - ponytail: `wb_preset` decodes as shot (S02 §3.5 is Phase 2), so no re-decode on its change.
//! - ponytail: `before` is ignored until S05 defines the "before" document (Phase 3).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[cfg(feature = "gpu")]
mod gpu;

use crate::edit::{EditDoc, EditError};
use crate::look::{AutoWb, Geometry, Params};
use crate::lut::Lut;
use crate::render::{self, Linear, Look, RenderError, WbPreset};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, RwLock, RwLockWriteGuard};
use std::time::{Instant, SystemTime};

/// The notice of the CPU path (S03 §2.3); also the text of the `E_PREVIEW_GPU_LOST` notice.
pub const NOTICE: &str = "Using the slower preview (no graphics acceleration).";
/// Decoded images held at once, and their byte budget (S03 §2.7).
const MAX_HELD: usize = 3;
const BUDGET: u64 = 3 << 29; // 1.5 GiB
/// A level is kept only while its long edge is at most this (S03 §2.10).
const LEVEL_MAX: usize = 4096;
/// Grain seed of the preview. ponytail: export seeds from the photo hash; the preview has no
/// hash in its API yet (S03 is silent), so its grain pattern differs from export's.
const SEED: u64 = 0;

/// Which backend renders (S03 §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Gpu { adapter: String },
    Cpu { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SessionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Zoom {
    Fit,
    Fill,
    /// 1.0 = 100 %; clamped to 0.05..=8.0.
    Ratio(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
}

/// What the UI sends (S03 §3.1): a document, not `Params`; fields as `RenderRequest`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DocRequest {
    pub request_id: u64,
    pub doc: EditDoc,
    pub view: View,
    pub before: bool,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    pub dragging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    Main,
    Hover,
    Explain,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub request_id: u64,
    pub session: SessionId,
    pub kind: FrameKind,
    pub width: u32,
    pub height: u32,
    /// `width·height·4` bytes, 8-bit sRGB RGBA.
    pub rgba: Vec<u8>,
    pub backend: Backend,
    /// From entry into the call to the bytes being ready.
    pub ms: f32,
    /// True only for the camera's embedded JPEG (S03 §2.22).
    pub embedded: bool,
}

/// 256 bins each (S03 §2.19). `Vec` rather than `[u32; 256]`: serde has no impl for arrays
/// above 32, and the app receives this as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
    let (look, v1) = crate::edit::to_v1(doc)?;
    let p = crate::look::resolve(&look.preset, &v1);
    Ok((look, p))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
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
}

impl Lanes {
    fn get(&mut self, kind: FrameKind) -> &mut Lane {
        match kind {
            FrameKind::Main => &mut self.main,
            FrameKind::Hover => &mut self.hover,
            FrameKind::Explain => &mut self.explain,
        }
    }
}

struct Session {
    id: SessionId,
    /// File and its size/mtime at `open`; `None` for `open_linear` (cannot be decoded again).
    source: Option<(PathBuf, Stamp)>,
    wb: WbPreset,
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
    px: Arc<Vec<[f32; 3]>>,
}

/// A held decode and what was measured on it at decode time (S03 §2.5).
struct Decoded {
    lin: Linear,
    /// Unique per decode (GPU upload key).
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    gen: u64,
    auto_ev: f32,
    wb_assist: Option<[f32; 3]>,
    wb_full: Option<[f32; 3]>,
    subject: OnceLock<Option<Vec<f32>>>,
    levels: Mutex<Vec<Level>>,
}

impl Decoded {
    /// The decode and its kept levels. ponytail: GPU slots are not counted (at most two
    /// viewport-sized rectangles, capped by `GPU_MAX_PX`).
    fn bytes(&self) -> u64 {
        let levels: usize = lock(&self.levels).iter().map(|l| l.px.len()).sum();
        ((self.lin.px.len() + levels) * std::mem::size_of::<[f32; 3]>()) as u64
    }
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
}

/// Where a frame comes from (S03 §3.3).
struct Plan {
    s: f32,
    /// Clockwise quarter turns of orientation + rotate.
    q: u8,
    straighten: Option<f64>,
    /// Decoded image scaled by `s`.
    level: (usize, usize),
    /// The frame: visible part of the scaled, cropped output.
    frame: Rect,
    /// What the frame needs, in level coordinates (whole level when straightened).
    need: Rect,
    /// `need` grown by the margin, clamped to the level.
    grow: Rect,
}

fn quarter_turns(orientation: u16, rotate: Option<u32>) -> u8 {
    let o = match orientation {
        6 => 1,
        3 => 2,
        8 => 3,
        _ => 0,
    };
    let r = match rotate.unwrap_or(0) {
        90 => 1,
        180 => 2,
        270 => 3,
        _ => 0,
    };
    (o + r) % 4
}

fn turned((w, h): (usize, usize), q: u8) -> (usize, usize) {
    if q % 2 == 1 {
        (h, w)
    } else {
        (w, h)
    }
}

/// v1 straighten size (render.rs `straighten`).
fn straight_dims((w, h): (usize, usize), deg: f64) -> (usize, usize) {
    let (w, h) = (w as f32, h as f32);
    let (s, c) = (deg as f32).to_radians().sin_cos();
    let k = 1.0 / (c.abs() + s.abs() * w.max(h) / w.min(h));
    (((w * k) as usize).max(1), ((h * k) as usize).max(1))
}

/// v1 crop rounding (render.rs `apply_geometry`).
fn crop_rect((iw, ih): (usize, usize), crop: Option<[f64; 4]>) -> Rect {
    let (iw, ih) = (iw.max(1), ih.max(1));
    let Some([x, y, w, h]) = crop else {
        return Rect {
            x: 0,
            y: 0,
            w: iw,
            h: ih,
        };
    };
    let (fw, fh) = (iw as f64, ih as f64);
    let (cx, cy) = (
        ((x * fw) as usize).min(iw.saturating_sub(1)),
        ((y * fh) as usize).min(ih.saturating_sub(1)),
    );
    Rect {
        x: cx,
        y: cy,
        w: ((w * fw) as usize).max(1).min(iw - cx),
        h: ((h * fh) as usize).max(1).min(ih - cy),
    }
}

/// The cropped output of a `dims` image (before orientation and rotate).
fn output(dims: (usize, usize), q: u8, g: &Geometry, st: Option<f64>) -> Rect {
    let b = turned(dims, q);
    crop_rect(st.map_or(b, |a| straight_dims(b, a)), g.crop)
}

/// Pixel of the unturned `w × h` image that lands at `(x, y)` after `q` clockwise turns
/// (the index maps of `image::imageops::rotate90/180/270`).
fn unturn(x: usize, y: usize, q: u8, (w, h): (usize, usize)) -> (usize, usize) {
    match q {
        1 => (y, h.saturating_sub(1 + x)),
        2 => (w.saturating_sub(1 + x), h.saturating_sub(1 + y)),
        3 => (w.saturating_sub(1 + y), x),
        _ => (x, y),
    }
}

fn unturn_rect(r: Rect, q: u8, dims: (usize, usize)) -> Rect {
    let a = unturn(r.x, r.y, q, dims);
    let b = unturn(
        r.x + r.w.saturating_sub(1),
        r.y + r.h.saturating_sub(1),
        q,
        dims,
    );
    Rect {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        w: a.0.abs_diff(b.0) + 1,
        h: a.1.abs_diff(b.1) + 1,
    }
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
    let q = quarter_turns(lin.orientation, g.rotate);
    let st = g.straighten.filter(|a| a.abs() > 0.01);
    let out = output((lin.w, lin.h), q, g, st);
    let (ow, oh) = (out.w as f32, out.h as f32);
    let (s, region, center) = match target {
        Target::Whole(edge) => ((edge / ow.max(oh)).min(1.0), (ow, oh), (0.5, 0.5)),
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
    let crop = output(level, q, g, st);
    let fw = ((region.0 * s).round() as usize).clamp(1, crop.w);
    let fh = ((region.1 * s).round() as usize).clamp(1, crop.h);
    let at = |c: f32, n: usize, f: usize| {
        ((c.clamp(0.0, 1.0) * n as f32 - f as f32 / 2.0)
            .round()
            .max(0.0) as usize)
            .min(n - f)
    };
    let frame = Rect {
        x: at(center.0, crop.w, fw),
        y: at(center.1, crop.h, fh),
        w: fw,
        h: fh,
    };
    let turned_level = turned(level, q);
    let need_turned = if st.is_some() {
        Rect {
            x: 0,
            y: 0,
            w: turned_level.0,
            h: turned_level.1,
        }
    } else {
        Rect {
            x: crop.x + frame.x,
            y: crop.y + frame.y,
            w: fw,
            h: fh,
        }
    };
    let need = unturn_rect(need_turned, q, level);
    // Margin (S03 §3.3): clarity radius of the full image + 16, in full-resolution pixels.
    let r = if p.clarity != 0.0 {
        (lin.w.min(lin.h) / 150).max(2)
    } else {
        0
    };
    let m = ((r + 16) as f32 * s).ceil() as usize;
    let (gx, gy) = (need.x.saturating_sub(m), need.y.saturating_sub(m));
    let grow = Rect {
        x: gx,
        y: gy,
        w: (need.x + need.w + m).min(level.0) - gx,
        h: (need.y + need.h + m).min(level.1) - gy,
    };
    Plan {
        s,
        q,
        straighten: st,
        level,
        frame,
        need,
        grow,
    }
}

/// Box downscale of the `w × h` image to `lw × lh`, only the pixels of `r` (S03 §2.10). At
/// `lw = w` each output pixel is one source pixel, copied exactly.
fn box_rect(
    src: &[[f32; 3]],
    (w, h): (usize, usize),
    (lw, lh): (usize, usize),
    r: Rect,
) -> Result<Vec<[f32; 3]>, PreviewError> {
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
                            *a += v;
                        }
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as f32;
                *o = acc.map(|a| a / n);
            }
        });
    Ok(out)
}

/// Pixels of `r` at the plan's level: from a kept level when it is at most 4096 on its long
/// edge, else downscaled straight from the decode (S03 §2.10).
fn region(
    dec: &Decoded,
    level: (usize, usize),
    r: Rect,
    fit: bool,
) -> Result<Vec<[f32; 3]>, PreviewError> {
    let full = (dec.lin.w, dec.lin.h);
    if level == full || level.0.max(level.1) > LEVEL_MAX {
        return box_rect(&dec.lin.px, full, level, r);
    }
    let px = {
        let mut levels = lock(&dec.levels);
        match levels.iter().find(|l| (l.w, l.h) == level) {
            Some(l) => l.px.clone(),
            None => {
                let whole = Rect {
                    x: 0,
                    y: 0,
                    w: level.0,
                    h: level.1,
                };
                let px = Arc::new(box_rect(&dec.lin.px, full, level, whole)?);
                // At most two per session: the Fit level and the current zoom level.
                levels.retain(|l| l.fit != fit);
                levels.push(Level {
                    w: level.0,
                    h: level.1,
                    fit,
                    px: px.clone(),
                });
                px
            }
        }
    };
    box_rect(&px, level, level, r)
}

/// Stage 5 on the 8-bit image of `pl.need` (see the module's Phase 1 limits).
fn finish(img: image::RgbImage, pl: &Plan, g: &Geometry) -> image::RgbImage {
    use image::imageops;
    let img = match pl.q {
        1 => imageops::rotate90(&img),
        2 => imageops::rotate180(&img),
        3 => imageops::rotate270(&img),
        _ => img,
    };
    let Some(st) = pl.straighten else {
        return img;
    };
    let g = Geometry {
        rotate: None,
        straighten: Some(st),
        crop: g.crop,
    };
    let img = render::apply_geometry(img, &g);
    let f = pl.frame;
    imageops::crop_imm(&img, f.x as u32, f.y as u32, f.w as u32, f.h as u32).to_image()
}

/// Clipping overlay (S03 §2.20); highlights win.
fn overlay(rgba: &mut [u8], highlights: bool, shadows: bool) {
    if !highlights && !shadows {
        return;
    }
    for px in rgba.chunks_exact_mut(4) {
        let rgb = px.iter().take(3);
        if highlights && rgb.clone().any(|&c| c >= 254) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        } else if shadows && rgb.clone().all(|&c| c <= 1) {
            px.copy_from_slice(&[0, 0, 255, 255]);
        }
    }
}

/// What one render needs from the request and the session.
struct Job<'a> {
    p: Params,
    auto_ev: f32,
    /// The LUT and its identity (preset key and LUT file), the GPU's bake cache key.
    lut: Option<(String, &'a Lut)>,
    subject: Option<(&'a [f32], f32)>,
    pl: Plan,
    fit: bool,
}

pub struct Engine {
    backend: Mutex<Backend>,
    #[cfg(feature = "gpu")]
    gpu: Mutex<Option<gpu::Gpu>>,
    notice: AtomicBool,
    sessions: Mutex<HashMap<SessionId, Arc<Session>>>,
    /// Held decodes, least recently used first.
    held: Mutex<Vec<(SessionId, Arc<Decoded>)>>,
    next: AtomicU64,
    decodes: AtomicU64,
    uploads: AtomicU64,
    budget: AtomicU64,
    /// Largest rectangle (pixels) developed on the GPU; larger frames go to the CPU.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    gpu_cap: AtomicU64,
    /// Test seam: `pause` holds it for writing, every draw reads it.
    gate: RwLock<()>,
}

/// ~64 MP of `rgba16float` work (×4 textures) per frame on the GPU (S03 §2.12).
const GPU_MAX_PX: u64 = 64 << 20;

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
        Engine {
            backend: Mutex::new(backend),
            #[cfg(feature = "gpu")]
            gpu: Mutex::new(gpu),
            notice: AtomicBool::new(false),
            sessions: Mutex::default(),
            held: Mutex::default(),
            next: AtomicU64::new(1),
            decodes: AtomicU64::new(0),
            uploads: AtomicU64::new(0),
            budget: AtomicU64::new(BUDGET),
            gpu_cap: AtomicU64::new(GPU_MAX_PX),
            gate: RwLock::new(()),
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

    /// Decode once and measure (S03 §2.5).
    pub fn open(&self, path: &Path, wb: WbPreset) -> Result<SessionId, PreviewError> {
        let st = stamp(path);
        let lin = render::decode(path, wb)?;
        self.decodes.fetch_add(1, Ordering::SeqCst);
        self.start(lin, Some((path.to_path_buf(), st)), wb)
    }

    /// A session on an already decoded image (tests; it cannot be decoded again once dropped).
    #[doc(hidden)]
    pub fn open_linear(&self, lin: Linear) -> Result<SessionId, PreviewError> {
        self.start(lin, None, WbPreset::AsShot)
    }

    /// Test hook: the byte budget of held decodes (default 1.5 GiB).
    #[doc(hidden)]
    pub fn set_budget(&self, bytes: u64) {
        self.budget.store(bytes, Ordering::SeqCst);
    }

    /// Test hook: the largest rectangle (pixels) developed on the GPU (default `GPU_MAX_PX`).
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

    fn start(
        &self,
        lin: Linear,
        source: Option<(PathBuf, Stamp)>,
        wb: WbPreset,
    ) -> Result<SessionId, PreviewError> {
        let id = SessionId(self.next.fetch_add(1, Ordering::SeqCst));
        self.hold(id, lin, false)?;
        lock(&self.sessions).insert(
            id,
            Arc::new(Session {
                id,
                source,
                wb,
                work: Mutex::new(()),
                lanes: Mutex::default(),
                cv: Condvar::new(),
            }),
        );
        Ok(id)
    }

    /// Measure a decode and hold it; drop least recently used decodes beyond 3 or the budget,
    /// never `id`'s (S03 §2.7). `reopen`: a re-decode, refused if the session closed meanwhile.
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
            auto_ev: render::auto_exposure_ev(&lin.px),
            wb_assist: render::wb_assist(&lin.px, AutoWb::Assist),
            wb_full: render::wb_assist(&lin.px, AutoWb::Full),
            subject: OnceLock::new(),
            levels: Mutex::default(),
            lin,
        });
        let mut held = lock(&self.held);
        // `close` removes the session before its decode, so under `held` this check is final.
        if reopen && !lock(&self.sessions).contains_key(&id) {
            return Err(PreviewError::Session);
        }
        held.retain(|(i, _)| *i != id);
        held.push((id, d.clone()));
        loop {
            let total: u64 = held.iter().map(|(_, d)| d.bytes()).sum();
            if held.len() <= MAX_HELD && total <= budget {
                break;
            }
            let Some(i) = held.iter().position(|(i, _)| *i != id) else {
                break;
            };
            held.remove(i);
        }
        Ok(d)
    }

    /// The session's decode, decoding again if it was dropped (S03 §2.7).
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
        if stamp(path) != *st {
            return Err(PreviewError::Session);
        }
        let lin = render::decode(path, sess.wb)?;
        self.decodes.fetch_add(1, Ordering::SeqCst);
        self.hold(sess.id, lin, true)
    }

    fn session(&self, id: SessionId) -> Result<Arc<Session>, PreviewError> {
        lock(&self.sessions)
            .get(&id)
            .cloned()
            .ok_or(PreviewError::Session)
    }

    pub fn close(&self, session: SessionId) {
        lock(&self.sessions).remove(&session);
        let mut held = lock(&self.held);
        #[cfg(feature = "gpu")]
        if let Some((_, d)) = held.iter().find(|(i, _)| *i == session) {
            if let Some(g) = lock(&self.gpu).as_mut() {
                g.forget(d.gen);
            }
        }
        held.retain(|(i, _)| *i != session);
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
        let target = Target::View {
            view: req.view,
            dragging: req.dragging,
        };
        let (img, backend) = self.draw(&sess, &req.params, req.look.as_ref(), target)?;
        let mut f = frame(img, backend);
        overlay(&mut f.rgba, req.clip_highlights, req.clip_shadows);
        Ok(f.done(req.request_id, session, FrameKind::Main, t0))
    }

    /// Preset hover (S03 §2.21): the whole output, long edge 320, own latest-wins lane.
    pub fn hover(
        &self,
        session: SessionId,
        request_id: u64,
        p: &Params,
        look: Option<&Look>,
    ) -> Result<Frame, PreviewError> {
        let t0 = Instant::now();
        let sess = self.session(session)?;
        let _slot = sess.enter(FrameKind::Hover, request_id)?;
        let (img, backend) = self.draw(&sess, p, look, Target::Whole(320.0))?;
        Ok(frame(img, backend).done(request_id, session, FrameKind::Hover, t0))
    }

    /// Histogram of the whole output from its own render, long edge 512 (S03 §2.19).
    pub fn histogram(
        &self,
        session: SessionId,
        p: &Params,
        look: Option<&Look>,
    ) -> Result<Histogram, PreviewError> {
        let sess = self.session(session)?;
        let (img, _) = self.draw(&sess, p, look, Target::Whole(512.0))?;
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
        for p in img.pixels() {
            let [r, g, b] = p.0;
            add(&mut h.r, r as usize);
            add(&mut h.g, g as usize);
            add(&mut h.b, b as usize);
            let y = 0.2126 * (r as f32 / 255.0)
                + 0.7152 * (g as f32 / 255.0)
                + 0.0722 * (b as f32 / 255.0);
            add(&mut h.luma, (y * 255.0).round().clamp(0.0, 255.0) as usize);
        }
        Ok(h)
    }

    /// `render` of a document (S03 §2.25): resolves it, then as `render`.
    pub fn render_doc(&self, session: SessionId, req: &DocRequest) -> Result<Frame, PreviewError> {
        let (look, params) = resolve_doc(&req.doc)?;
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

    /// Preset hover of a document (S03 §3.1): `doc` with its preset replaced by the installed
    /// `preset_id` at strength 1.0, then as `hover`.
    // ponytail: only the preset reference and strength change; S05's apply-preset (Phase 3) may
    // also reset other fields, and this follows it then.
    pub fn hover_doc(
        &self,
        session: SessionId,
        request_id: u64,
        doc: &EditDoc,
        preset_id: &str,
    ) -> Result<Frame, PreviewError> {
        let installed = crate::presets::find(preset_id).map_err(|_| EditError::PresetMissing {
            r#ref: preset_id.to_string(),
        })?;
        let doc = EditDoc {
            preset: Some(installed.preset.key()),
            strength: Some(1.0),
            ..doc.clone()
        };
        let (look, params) = resolve_doc(&doc)?;
        self.hover(session, request_id, &params, Some(&look))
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
        let mut f = frame(img.into_rgb8(), self.backend());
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
    ) -> Result<(image::RgbImage, Backend), PreviewError> {
        if let Some(l) = look {
            if l.preset.lut.is_some() && l.lut.is_none() {
                return Err(RenderError::LutMissing(l.preset.key()).into());
            }
        }
        let _gate = self.gate.read().unwrap_or_else(|p| p.into_inner());
        let _work = lock(&sess.work);
        let dec = self.decoded(sess)?;
        let mut p = p.clone();
        p.wb_auto = match p.auto_wb {
            AutoWb::Off => None,
            AutoWb::Assist => dec.wb_assist,
            AutoWb::Full => dec.wb_full,
        };
        let auto_ev = dec.auto_ev + p.exposure_target_ev;
        let mask = if p.subject_lift > 0.0 {
            dec.subject
                .get_or_init(|| {
                    let lin = &dec.lin;
                    let gain = (auto_ev + p.exposure_ev).exp2();
                    let m = render::subject_mask(&lin.px, lin.w, lin.h, gain, p.subject_lift);
                    if m.is_none() {
                        eprintln!("preview: no subject mask (model absent or failed); no lift");
                    }
                    m.map(|(m, _)| m)
                })
                .as_deref()
        } else {
            None
        };
        let gpu_on = matches!(self.backend(), Backend::Gpu { .. });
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
            fit,
            p,
        };
        let (img, backend) = self.develop(&dec, &job)?;
        Ok((finish(img, &job.pl, &job.p.geometry), backend))
    }

    /// Stages 2–4 of `job.pl.grow`, trimmed to `job.pl.need`, on the GPU when there is one.
    fn develop(&self, dec: &Decoded, j: &Job) -> Result<(image::RgbImage, Backend), PreviewError> {
        #[cfg(feature = "gpu")]
        if let Some(out) = self.develop_gpu(dec, j)? {
            return Ok(out);
        }
        let (g, (lw, lh)) = (j.pl.grow, j.pl.level);
        let mut px = region(dec, j.pl.level, g, j.fit)?;
        let f = render::develop_region(
            &mut px,
            g.w,
            g.h,
            (g.x as u32, g.y as u32),
            (lw as u32, lh as u32),
            j.auto_ev,
            &j.p,
            j.lut.as_ref().map(|l| l.1),
            SEED,
            j.subject,
            j.pl.s,
        );
        let backend = match self.backend() {
            // ponytail: a rectangle above the adapter's texture limit or `gpu_cap` renders on the
            // CPU for that frame only; S03 §3.5's "largest s that fits" is the upgrade (Phase 3,
            // S03-A18).
            Backend::Gpu { .. } => cpu("texture limit"),
            b => b,
        };
        Ok((trim(render::quantize8(&f), j), backend))
    }

    #[cfg(feature = "gpu")]
    fn develop_gpu(
        &self,
        dec: &Decoded,
        j: &Job,
    ) -> Result<Option<(image::RgbImage, Backend)>, PreviewError> {
        let mut slot = lock(&self.gpu);
        let Some(g) = slot.as_mut() else {
            return Ok(None);
        };
        let (r, (lw, lh)) = (j.pl.grow, j.pl.level);
        if !g.fits(r.w, r.h) || (r.w * r.h) as u64 > self.gpu_cap.load(Ordering::SeqCst) {
            eprintln!(
                "preview: {}×{} exceeds the GPU limit; this frame on the CPU",
                r.w, r.h
            );
            return Ok(None);
        }
        let key = (dec.gen, [lw, lh, r.x, r.y, r.w, r.h]);
        if !g.has(&key) {
            let px = region(dec, j.pl.level, r, j.fit)?;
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
            let cells = |o: usize, n: usize| -> Vec<u32> {
                (o..o + n).map(|x| (x as f32 / size) as u32).collect()
            };
            (cells(r.x, r.w), cells(r.y, r.h))
        });
        let uni = gpu::Uni::new(&gpu::UniIn {
            p: &j.p,
            auto_ev: j.auto_ev,
            subject_ev: j.subject.map(|s| s.1),
            origin: (r.x, r.y),
            full: (lw, lh),
            size: (r.w, r.h),
            clarity_r,
            lut: j.lut.as_ref().map(|l| l.1),
            seed: SEED,
        });
        let cells = cells.as_ref().map(|(x, y)| (x.as_slice(), y.as_slice()));
        let lut = j.lut.as_ref().map(|(k, l)| (k.as_str(), *l));
        match g.draw(&key, &uni, lut, j.subject.map(|s| (dec.gen, s.0)), cells) {
            Ok(rgba) => {
                let rgb: Vec<u8> = rgba
                    .chunks_exact(4)
                    .flat_map(|c| c.iter().take(3).copied())
                    .collect();
                let backend = Backend::Gpu {
                    adapter: g.name().to_string(),
                };
                Ok(image::RgbImage::from_raw(r.w as u32, r.h as u32, rgb)
                    .map(|img| (trim(img, j), backend)))
            }
            Err(gpu::GpuLost) => {
                // S03 §2.4: this frame and every later one on the CPU, one notice.
                eprintln!("preview: GPU failure; the CPU path renders until restart");
                *slot = None;
                *lock(&self.backend) = cpu("gpu lost");
                self.notice.store(true, Ordering::SeqCst);
                Ok(None)
            }
        }
    }
}

/// `job.pl.need` out of the developed `job.pl.grow` image.
fn trim(img: image::RgbImage, j: &Job) -> image::RgbImage {
    let (g, n) = (j.pl.grow, j.pl.need);
    image::imageops::crop_imm(
        &img,
        (n.x - g.x) as u32,
        (n.y - g.y) as u32,
        n.w as u32,
        n.h as u32,
    )
    .to_image()
}

fn frame(img: image::RgbImage, backend: Backend) -> Frame {
    let (width, height) = img.dimensions();
    let rgba = img
        .pixels()
        .flat_map(|p| {
            let [r, g, b] = p.0;
            [r, g, b, 255]
        })
        .collect();
    Frame {
        request_id: 0,
        session: SessionId(0),
        kind: FrameKind::Main,
        width,
        height,
        rgba,
        backend,
        ms: 0.0,
        embedded: false,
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
