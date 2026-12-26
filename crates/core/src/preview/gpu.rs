// SPDX-License-Identifier: GPL-3.0-or-later
//! wgpu path of the preview (S03 §2.12): S02 stages 2–5 as fragment passes over the uploaded
//! rectangle (`rgba16float`): the `nr` wavelet levels when on (`rgba32float`), scene (with the
//! `nr` inverse and `curve`), the clarity blur when on, stage 4,
//! the sharpen passes when on, and the stage-5 resample when the geometry moves pixels; written
//! as `rgba8unorm` and read back. A neutral op adds no pass (S02 §2.3). Device setup, formats and
//! readback follow spike K1 (`spikes/src/bin/k1.rs`).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::local::{Grid, Layer};
use crate::look::{Curves, Params};
use crate::lut::Lut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use rayon::prelude::*;

const WGSL: &str = include_str!("../shaders/preview.wgsl");
const HALF: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// `nr` planes and bands: f32, so the sums match the CPU's.
const NRF: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// Uploaded rectangles kept (the main view and the histogram or hover render).
const SLOTS: usize = 2;
/// Stage-5 maps kept: the main view, the histogram and the hover render.
const MAPS: usize = 3;

/// Device lost, or a shader, pipeline or validation failure (S03 §2.4).
pub(super) struct GpuLost;

/// Upload identity: decode generation, `base_key`, level size and the rectangle.
pub(super) type Key = (u64, u64, [usize; 6]);

/// Uniforms of `preview.wgsl` (`struct U`), same order.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Uni {
    a: [f32; 4],
    wb: [f32; 4],
    tone: [f32; 4],
    sv: [f32; 4],
    hsl: [[f32; 4]; 8],
    disp: [f32; 4],
    sh: [f32; 4],
    hi: [f32; 4],
    mi: [f32; 4],
    geo: [f32; 4],
    grain: [f32; 4],
    dims: [i32; 4],
    seed: [u32; 4],
    nrv: [f32; 4],
    nrt: [[f32; 4]; 5],
    ex: [f32; 4],
    kern: [[f32; 4]; 5],
    cm: [u32; 4],
    /// `detail.dehaze`: airlight R, G, B; strength 0..1 (0 = off).
    hz: [f32; 4],
    /// `wb_preset` (render.rs `CamWb`): rows of `to_cam` with the coefficients in w, then rows of `to_rgb`, the
    /// highest recorded values in w (0 = off).
    cam: [[f32; 4]; 3],
    rgb: [[f32; 4]; 3],
    /// render.rs `tone_slopes`.
    tn: [[f32; 4]; crate::render::TONE_N],
    /// Masks: the white balance at `temp` and `tint` 0, and how many there are.
    lw: [f32; 4],
    /// The photo's own temp, tint, contrast and saturation.
    own: [f32; 4],
    /// What each mask adds where its weight is 1, and its place in the texture.
    loc: [[[f32; 4]; 3]; MAX_MASKS],
}

pub(super) struct UniIn<'a> {
    pub p: &'a Params,
    pub auto_ev: f32,
    /// Subject EV when a mask is used.
    pub subject_ev: Option<f32>,
    pub origin: (usize, usize),
    pub full: (usize, usize),
    pub size: (usize, usize),
    pub clarity_r: usize,
    pub lut: Option<&'a Lut>,
    pub seed: u64,
    /// `rendered_width / full_width` (S02 §2.6): sets the `nr` levels and the sharpen sigma.
    pub scale: f32,
    pub curves: Option<&'a CurveTex>,
    /// `Linear::fades`: highlight desaturation runs (S02 §3.3).
    pub desat: bool,
    /// `Gpu::set_layers` of `p.local_layers`.
    pub layers: &'a [usize],
}

/// The `curve` tables of the preset's then the photo's curves (S02 §3.7): rows `set·4 + (luma,
/// r, g, b)` of 1024 entries, built by `render::curve_table`; identity channels stay 0 and unset
/// in `mask`.
pub(super) struct CurveTex {
    data: Vec<f32>,
    mask: u32,
}

use crate::edit::local::MAX_MASKS;
use crate::render::CURVE_N;

impl CurveTex {
    /// `None` when every channel of both curve sets is the identity (no work, S02 §2.3).
    pub(super) fn new(preset: &Curves, photo: &Curves) -> Option<CurveTex> {
        let mut data = vec![0f32; CURVE_N * 8];
        let mut mask = 0u32;
        let sets = [preset, photo];
        for (si, set) in sets.into_iter().enumerate() {
            for (ci, points) in [&set.luma, &set.r, &set.g, &set.b].into_iter().enumerate() {
                // The CPU's own identity rule and table (render.rs `curve_channel`).
                let Some(table) = crate::render::curve_channel(points) else {
                    continue;
                };
                let row = si * 4 + ci;
                mask |= 1 << row;
                if let Some(dst) = data.get_mut(row * CURVE_N..(row + 1) * CURVE_N) {
                    for (d, t) in dst.iter_mut().zip(&table) {
                        *d = *t;
                    }
                }
            }
        }
        (mask != 0).then_some(CurveTex { data, mask })
    }
}

impl Uni {
    /// The per-render constants, computed on the CPU exactly as `render::develop_region` does.
    pub(super) fn new(i: &UniIn) -> Uni {
        let p = i.p;
        let wb = crate::render::wb_multipliers(p);
        let sig = crate::render::Sigmoid::new(p.contrast, p.skew);
        // `detail.nr` from the CPU's own plan; the preview always sets the photo's σ.
        let (mut nrv, mut nrt) = ([0f32; 4], [[0f32; 4]; 5]);
        if let Some(n) = crate::render::nr_plan(p, p.nr_sigma.unwrap_or([0.0; 3]), i.scale) {
            nrv = [n.var[0], n.var[1], n.var[2], n.levels.len() as f32];
            for (d, l) in nrt.iter_mut().zip(&n.levels) {
                *d = [l.t[0], l.t[1], l.t[2], l.step as f32];
            }
        }
        // `detail.sharpen` (render.rs `sharpen_plan`).
        let mut ex = [0f32; 4];
        let mut kern = [[0f32; 4]; 5];
        let amount = p.sharpen_amount.clamp(0.0, 100.0);
        if amount > 0.0 {
            if let Some(taps) = crate::render::sharpen_kernel(p.sharpen_radius, i.scale) {
                ex = [
                    amount / 100.0,
                    0.08 * p.sharpen_masking.clamp(0.0, 100.0) / 100.0,
                    (taps.len() / 2) as f32,
                    0.0,
                ];
                for (k, t) in taps.into_iter().enumerate() {
                    if let Some(c) = kern.get_mut(k / 4).and_then(|v| v.get_mut(k % 4)) {
                        *c = t;
                    }
                }
            }
        }
        let hsl_on = p.hsl.iter().any(|a| a.iter().any(|&v| v != 0.0));
        let split = crate::render::split_colours(&p.split);
        let ([sh, mi, hi], bal) = split.unwrap_or_default();
        let lut_s = match i.lut {
            Some(_) => p.lut_strength.clamp(0.0, 1.5),
            None => 0.0,
        };
        let (mut cam, mut rgb) = ([[0f32; 4]; 3], [[0f32; 4]; 3]);
        if let Some(c) = &p.wb_cam {
            for ((d, [x, y, z]), k) in cam.iter_mut().zip(c.to_cam).zip(c.wb) {
                *d = [x, y, z, k];
            }
            let ([r, g, b], [x, y, z]) = (c.to_rgb, c.top);
            rgb = [(r, x), (g, y), (b, z)].map(|([r, g, b], top)| [r, g, b, top]);
        }
        let mut hsl = [[0f32; 4]; 8];
        for (d, s) in hsl.iter_mut().zip(&p.hsl) {
            *d = [s[0], s[1], s[2], 0.0];
        }
        let mut loc = [[[0f32; 4]; 3]; MAX_MASKS];
        for ((d, l), at) in loc.iter_mut().zip(&p.local_layers).zip(i.layers) {
            // The order of `local::amounts` in, the one of `u.tone` and `own` out.
            let [ev, con, hi, sh, wh, bl, temp, tint, sat] = l.add;
            *d = [
                [sh, hi, bl, wh],
                [temp, tint, con, sat],
                [ev, *at as f32, 0.0, 0.0],
            ];
        }
        let lw = crate::render::wb_multipliers_at(p, 0.0, 0.0);
        Uni {
            a: [
                (i.auto_ev + p.exposure_ev).exp2(),
                i.subject_ev.unwrap_or(0.0),
                p.mono,
                if hsl_on { 1.0 } else { 0.0 },
            ],
            wb: [wb[0], wb[1], wb[2], 0.0],
            tone: [p.shadows, p.highlights, p.blacks, p.whites],
            sv: [p.saturation, p.vibrance, sig.c, sig.k],
            hsl,
            disp: [
                p.clarity / 100.0 * 0.6,
                lut_s,
                (p.fade / 100.0 * 0.15).clamp(0.0, 0.15),
                p.vignette,
            ],
            sh: [sh[0], sh[1], sh[2], bal],
            hi: [hi[0], hi[1], hi[2], if split.is_some() { 1.0 } else { 0.0 }],
            mi: [
                mi[0],
                mi[1],
                mi[2],
                if p.split[3] == 0.0 { 0.0 } else { 1.0 },
            ],
            geo: [
                i.origin.0 as f32,
                i.origin.1 as f32,
                i.full.0 as f32,
                i.full.1 as f32,
            ],
            grain: [p.grain_amount, 0.0, 0.0, 0.0],
            dims: [
                i.size.0 as i32,
                i.size.1 as i32,
                i.clarity_r as i32,
                i.lut.map_or(0, |l| l.size as i32),
            ],
            seed: [
                i.seed as u32,
                (i.seed >> 32) as u32,
                u32::from(i.subject_ev.is_some()),
                0,
            ],
            nrv,
            nrt,
            ex: [ex[0], ex[1], ex[2], if i.desat { 1.0 } else { 0.0 }],
            kern,
            cm: [i.curves.map_or(0, |c| c.mask), 0, 0, 0],
            hz: match (&p.haze, p.dehaze.clamp(0.0, 100.0)) {
                (Some(m), s) if s > 0.0 => [m.air[0], m.air[1], m.air[2], s / 100.0],
                _ => [0.0; 4],
            },
            cam,
            rgb,
            tn: *crate::render::tone_slopes(),
            lw: [lw[0], lw[1], lw[2], i.layers.len().min(MAX_MASKS) as f32],
            own: [p.temp, p.tint, p.contrast, p.saturation],
            loc,
        }
    }

    fn nr_key(&self) -> NrKey {
        let [[_, _, _, signed], ..] = self.rgb;
        (self.nrt, self.nrv[3], signed != 0.0, self.ex[3] != 0.0)
    }
}

/// The `rgba8unorm` target and readback buffer of a frame size.
struct Out {
    w: u32,
    h: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    rb: wgpu::Buffer,
}

/// One uploaded rectangle with its intermediates; the output is made at the frame size.
struct Slot {
    key: Key,
    w: u32,
    h: u32,
    src: wgpu::TextureView,
    a: wgpu::TextureView,
    b: wgpu::TextureView,
    c: wgpu::TextureView,
    /// `nr` ping-pong planes and bands (`rgba32float`), made on the first render with `nr` on.
    nr: Option<[wgpu::TextureView; 4]>,
    /// What the planes in `nr` were made with (`Uni::nr_key`); `None` until a frame with `nr` was drawn.
    nr_done: Option<NrKey>,
    out: Option<Out>,
}

/// The grids of the masks (`R16Float`), one layer each. A grid keeps its layer while it is used, whatever its place in
/// the list, so a changed shape sends one.
struct Masks {
    gen: u64,
    w: u32,
    h: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    held: Vec<Weak<Grid>>,
}

/// Every uniform the `nr` passes read: the levels, how many, and the two switches of `src_px` (camera RGB kept
/// signed, highlight fade). The rest of their input is the slot's upload.
type NrKey = ([[f32; 4]; 5], f32, bool, bool);

/// Identity of a stage-5 source-position map (decode, level, frame, geometry).
pub(super) type GeoKey = Vec<u64>;

pub(super) struct Gpu {
    name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    bgl: wgpu::BindGroupLayout,
    scene: wgpu::RenderPipeline,
    nr_in: wgpu::RenderPipeline,
    /// One per `nr` level (`LEVEL` override), writing planes and bands.
    nr_lv: Vec<wgpu::RenderPipeline>,
    blur_h: wgpu::RenderPipeline,
    blur_v: wgpu::RenderPipeline,
    /// Stage 4 whole, to `rgba8unorm` (no geometry pass) or to float (geometry pass).
    display_o: wgpu::RenderPipeline,
    display_h: wgpu::RenderPipeline,
    /// Stage 4 up to the vignette, then the sharpen passes; `final_*` as `display_*`.
    style: wgpu::RenderPipeline,
    sh_h: wgpu::RenderPipeline,
    sh_v: wgpu::RenderPipeline,
    final_o: wgpu::RenderPipeline,
    final_h: wgpu::RenderPipeline,
    geo: wgpu::RenderPipeline,
    probe: wgpu::RenderPipeline,
    ubuf: wgpu::Buffer,
    /// 1×1 stand-ins for unused bindings.
    dummy_f: wgpu::TextureView,
    dummy_3d: wgpu::TextureView,
    dummy_u: wgpu::TextureView,
    dummy_a: wgpu::TextureView,
    failed: Arc<AtomicBool>,
    slots: Vec<Slot>,
    /// The last baked LUT, by identity (preset key and LUT file).
    lut: Option<(String, wgpu::TextureView)>,
    /// The last subject mask, by decode generation (one mask per decode).
    mask: Option<(u64, wgpu::TextureView)>,
    /// The last dehaze map (`Rg32Float`) with its decode generation; a decode has one per `wb_preset`.
    haze: Option<(u64, Arc<crate::render::HazeMap>, wgpu::TextureView)>,
    /// The last curve tables, by their content.
    curves: Option<(Vec<f32>, wgpu::TextureView)>,
    /// The source-position maps (`Rg32Float`, frame size) by identity, least recently used first,
    /// at most `MAPS`.
    maps: Vec<(GeoKey, u32, u32, wgpu::TextureView)>,
    /// `None` while the last render had no mask.
    masks: Option<Masks>,
    /// Grids sent so far (test stat).
    mask_uploads: u64,
    /// Passes the last `draw` ran (test stat: a neutral op adds none, S02 §2.3).
    last_passes: usize,
}

fn bpr(w: u32, bytes: u32) -> u32 {
    (w * bytes).div_ceil(256) * 256
}

/// f32 → IEEE half, round to nearest even (no `half` crate in core).
fn f16_bits(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let man = b & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    let (half, rem, mid) = if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        (m >> shift, m & ((1 << shift) - 1), 1 << (shift - 1))
    } else {
        (((e as u32) << 10) | (man >> 13), man & 0x1fff, 0x1000)
    };
    let up = rem > mid || (rem == mid && half & 1 == 1);
    sign | (half + u32::from(up)) as u16
}

impl Gpu {
    /// Adapter, device and pipelines (S03 §2.1). `Err` = no usable adapter.
    pub(super) fn new() -> Result<Gpu, String> {
        crate::failpoint!("preview.no_adapter", "failpoint preview.no_adapter");
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
            .map_err(|e| e.to_string())?;
        let failed = Arc::new(AtomicBool::new(false));
        let f = failed.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            eprintln!("preview: GPU error: {e}");
            f.store(true, Ordering::SeqCst);
        }));
        let f = failed.clone();
        device.set_device_lost_callback(move |_, msg| {
            eprintln!("preview: GPU device lost: {msg}");
            f.store(true, Ordering::SeqCst);
        });

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let tex = |sample_type, view_dimension| wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        let float = wgpu::TextureSampleType::Float { filterable: false };
        let d2 = wgpu::TextureViewDimension::D2;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, tex(float, d2)),
                entry(2, tex(float, d2)),
                entry(3, tex(float, wgpu::TextureViewDimension::D3)),
                entry(4, tex(wgpu::TextureSampleType::Uint, d2)),
                entry(5, tex(wgpu::TextureSampleType::Uint, d2)),
                entry(6, tex(float, d2)),
                entry(7, tex(float, d2)),
                entry(8, tex(float, d2)),
                entry(9, tex(float, wgpu::TextureViewDimension::D2Array)),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipe = |fs: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let nr_in = pipe("fs_nr_in", NRF);
        let nr_lv: Vec<wgpu::RenderPipeline> = (0..crate::render::NR_LEVELS)
            .map(|l| {
                let constants = [("LEVEL", l as f64)];
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: None,
                    layout: Some(&pl),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_nr_level"),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &constants,
                            ..Default::default()
                        },
                        targets: &[Some(NRF.into()), Some(NRF.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();
        let (scene, blur_h, blur_v) = (
            pipe("fs_scene", HALF),
            pipe("fs_blur_h", HALF),
            pipe("fs_blur_v", HALF),
        );
        let (display_o, display_h) = (pipe("fs_display", OUT), pipe("fs_display", HALF));
        let (style, sh_h, sh_v) = (
            pipe("fs_style", HALF),
            pipe("fs_sh_h", HALF),
            pipe("fs_sh_v", HALF),
        );
        let (final_o, final_h) = (pipe("fs_final", OUT), pipe("fs_final", HALF));
        let (geo, probe) = (
            pipe("fs_geo", OUT),
            pipe("fs_probe", wgpu::TextureFormat::R32Uint),
        );
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Uni>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let info = adapter.get_info();
        let mut g = Gpu {
            name: format!("{} ({:?})", info.name, info.backend),
            dummy_f: texture(
                &device,
                &queue,
                (1, 1, 1),
                wgpu::TextureFormat::R32Float,
                &[0; 4],
                4,
            ),
            dummy_3d: texture(
                &device,
                &queue,
                (1, 1, 1),
                wgpu::TextureFormat::Rgba32Float,
                &[0; 16],
                16,
            ),
            dummy_u: texture(
                &device,
                &queue,
                (1, 1, 1),
                wgpu::TextureFormat::R32Uint,
                &[0; 4],
                4,
            ),
            dummy_a: mask_texture(&device, 1, 1, 1).1,
            device,
            queue,
            bgl,
            scene,
            nr_in,
            nr_lv,
            blur_h,
            blur_v,
            display_o,
            display_h,
            style,
            sh_h,
            sh_v,
            final_o,
            final_h,
            geo,
            probe,
            ubuf,
            failed,
            slots: Vec::new(),
            lut: None,
            mask: None,
            haze: None,
            curves: None,
            maps: Vec::new(),
            masks: None,
            mask_uploads: 0,
            last_passes: 0,
        };
        // A shader or pipeline failure shows up here, through the error handler.
        g.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        if g.failed.load(Ordering::SeqCst) {
            return Err("shader or pipeline creation failed".into());
        }
        g.slots.reserve(SLOTS);
        Ok(g)
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// Whether a `w × h` rectangle fits the adapter's texture limit.
    pub(super) fn fits(&self, w: usize, h: usize) -> bool {
        let max = self.device.limits().max_texture_dimension_2d as usize;
        w.max(h) <= max && w > 0 && h > 0
    }

    /// Bytes of the uploaded rectangles with their intermediates, outputs and readback buffers,
    /// and of the stage-5 maps and the masks, counted against the preview budget (S03 §2.7, §2.12). The LUT,
    /// subject mask and curve tables (each under 1 MiB) are not counted.
    pub(super) fn bytes(&self) -> u64 {
        let px = |w: u32, h: u32| u64::from(w) * u64::from(h);
        let slots: u64 = self
            .slots
            .iter()
            .map(|s| {
                let out = s.out.as_ref().map_or(0, |o| {
                    px(o.w, o.h) * 4 + u64::from(bpr(o.w, 4)) * u64::from(o.h)
                });
                // `src`, `a`, `b` and `c`: `rgba16float`, 8 bytes a texel each; `nr`: four
                // `rgba32float`, 16 bytes a texel each
                let nr = if s.nr.is_some() { px(s.w, s.h) * 64 } else { 0 };
                px(s.w, s.h) * 32 + nr + out
            })
            .sum();
        let maps: u64 = self.maps.iter().map(|m| px(m.1, m.2) * 8).sum();
        slots + maps + self.masks().1
    }

    /// Grids sent so far, and the bytes of the texture that holds them.
    pub(super) fn masks(&self) -> (u64, u64) {
        let bytes = self.masks.as_ref().map_or(0, |m| {
            u64::from(m.w) * u64::from(m.h) * 2 * m.held.len() as u64
        });
        (self.mask_uploads, bytes)
    }

    /// Sends the grids of `layers` that are not there yet and gives the place of each; without any the texture goes.
    pub(super) fn set_layers(&mut self, gen: u64, layers: &[Layer]) -> Vec<usize> {
        let Some(first) = layers.first() else {
            self.masks = None;
            return Vec::new();
        };
        let (w, h) = (first.grid.w as u32, first.grid.h as u32);
        let fits = |m: &Masks| (m.w, m.h) == (w, h) && m.held.len() >= layers.len();
        let mut m = self.masks.take().filter(fits).unwrap_or_else(|| {
            let (tex, view) = mask_texture(&self.device, w, h, layers.len() as u32);
            Masks {
                gen,
                w,
                h,
                tex,
                view,
                held: layers.iter().map(|_| Weak::new()).collect(),
            }
        });
        m.gen = gen;
        let is = |held: &Weak<Grid>, l: &Layer| std::ptr::eq(held.as_ptr(), Arc::as_ptr(&l.grid));
        let mut at = Vec::with_capacity(layers.len());
        for l in layers {
            let i = m.held.iter().position(|g| is(g, l)).or_else(|| {
                let free = |g: &Weak<Grid>| !layers.iter().any(|l| is(g, l));
                let i = m.held.iter().position(free)?;
                *m.held.get_mut(i)? = Arc::downgrade(&l.grid);
                let half: Vec<u16> = l.grid.px.par_iter().map(|v| f16_bits(*v)).collect();
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &m.tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: i as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&half),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 2),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                self.mask_uploads += 1;
                Some(i)
            });
            // `held` has a place for each.
            at.push(i.unwrap_or(0));
        }
        self.masks = Some(m);
        at
    }

    /// Is `key` uploaded? Marks it most recently used.
    pub(super) fn has(&mut self, key: &Key) -> bool {
        let Some(i) = self.slots.iter().position(|s| &s.key == key) else {
            return false;
        };
        let s = self.slots.remove(i);
        self.slots.push(s);
        true
    }

    /// Upload the rectangle as `rgba16float` with its intermediates (S03 §2.12).
    pub(super) fn upload(&mut self, key: Key, px: &[[f32; 3]], w: usize, h: usize) {
        let (w, h) = (w as u32, h as u32);
        let data: Vec<u8> = px
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 1.0])
            .flat_map(|c| f16_bits(c).to_le_bytes())
            .collect();
        let src = texture(&self.device, &self.queue, (w, h, 1), HALF, &data, 8);
        let target = |format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let rt = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let view = |t: wgpu::Texture| t.create_view(&Default::default());
        let slot = Slot {
            key,
            w,
            h,
            src,
            a: view(target(HALF, rt)),
            b: view(target(HALF, rt)),
            c: view(target(HALF, rt)),
            nr: None,
            nr_done: None,
            out: None,
        };
        if self.slots.len() >= SLOTS {
            self.slots.remove(0);
        }
        self.slots.push(slot);
    }

    /// Drop the uploads of a decode (its session closed).
    pub(super) fn forget(&mut self, gen: u64) {
        self.slots.retain(|s| s.key.0 != gen);
        if self.mask.as_ref().is_some_and(|m| m.0 == gen) {
            self.mask = None;
        }
        if self.haze.as_ref().is_some_and(|m| m.0 == gen) {
            self.haze = None;
        }
        self.maps.retain(|m| m.0.first() != Some(&gen));
        if self.masks.as_ref().is_some_and(|m| m.gen == gen) {
            self.masks = None;
        }
    }

    /// Is the source-position map `key` uploaded? Marks it most recently used.
    pub(super) fn has_map(&mut self, key: &GeoKey) -> bool {
        let Some(i) = self.maps.iter().position(|m| &m.0 == key) else {
            return false;
        };
        let m = self.maps.remove(i);
        self.maps.push(m);
        true
    }

    /// Upload the stage-5 map: for each pixel of the `w × h` frame, its source position in level
    /// coordinates (`geometry::Mapper`, the CPU's own maths).
    pub(super) fn set_map(&mut self, key: GeoKey, (w, h): (usize, usize), map: &[[f32; 2]]) {
        let t = texture(
            &self.device,
            &self.queue,
            (w as u32, h as u32, 1),
            wgpu::TextureFormat::Rg32Float,
            bytemuck::cast_slice(map),
            8,
        );
        if self.maps.len() >= MAPS {
            self.maps.remove(0);
        }
        self.maps.push((key, w as u32, h as u32, t));
    }

    /// Run the passes on the uploaded rectangle and read the RGBA8 result back (the frame size
    /// with a map, else the rectangle's). `lut`, `mask`, `curves` and the map carry their identity;
    /// the textures are baked again only when it changes.
    pub(super) fn draw(&mut self, a: &Draw) -> Result<Vec<u8>, GpuLost> {
        let (key, u, lut, mask, cells) = (a.key, a.u, a.lut, a.mask, a.cells);
        if let Some(c) = a.curves {
            if self.curves.as_ref().is_none_or(|k| k.0 != c.data) {
                let data: Vec<u8> = c.data.iter().flat_map(|v| v.to_le_bytes()).collect();
                let t = texture(
                    &self.device,
                    &self.queue,
                    (CURVE_N as u32, 8, 1),
                    wgpu::TextureFormat::R32Float,
                    &data,
                    4,
                );
                self.curves = Some((c.data.clone(), t));
            }
        }
        if let Some((id, l)) = lut {
            if self.lut.as_ref().is_none_or(|c| c.0 != id) {
                // ponytail: the table is baked by `Lut::apply` on the grid over 0..1 (the fields
                // are private to lut.rs); exact for the default domain 0..1 of every bundled LUT.
                let n = l.size;
                let k = (n - 1) as f32;
                let mut data = Vec::with_capacity(n * n * n * 16);
                for b in 0..n {
                    for g in 0..n {
                        for r in 0..n {
                            let c = l.apply([r as f32 / k, g as f32 / k, b as f32 / k]);
                            for v in [c[0], c[1], c[2], 1.0] {
                                data.extend_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                }
                let n = n as u32;
                let t = texture(
                    &self.device,
                    &self.queue,
                    (n, n, n),
                    wgpu::TextureFormat::Rgba32Float,
                    &data,
                    16,
                );
                self.lut = Some((id.to_string(), t));
            }
        }
        if let Some((gen, m)) = mask {
            if self.mask.as_ref().is_none_or(|c| c.0 != gen) {
                let side = (m.len() as f64).sqrt().round() as u32;
                let data: Vec<u8> = m.iter().flat_map(|v| v.to_le_bytes()).collect();
                let t = texture(
                    &self.device,
                    &self.queue,
                    (side, side, 1),
                    wgpu::TextureFormat::R32Float,
                    &data,
                    4,
                );
                self.mask = Some((gen, t));
            }
        }
        if let Some((gen, m)) = a.haze {
            if self.haze.as_ref().is_none_or(|c| !Arc::ptr_eq(&c.1, m)) {
                let data: Vec<u8> =
                    m.ab.iter()
                        .flatten()
                        .flat_map(|v| v.to_le_bytes())
                        .collect();
                let t = texture(
                    &self.device,
                    &self.queue,
                    (m.w as u32, m.h as u32, 1),
                    wgpu::TextureFormat::Rg32Float,
                    &data,
                    8,
                );
                self.haze = Some((gen, m.clone(), t));
            }
        }
        let i = self
            .slots
            .iter()
            .position(|s| &s.key == key)
            .ok_or(GpuLost)?;
        let map_v = match a.geo {
            Some(k) => match self.maps.iter().find(|m| &m.0 == k) {
                Some((_, w, h, v)) => Some(((*w, *h), v)),
                None => return Err(GpuLost),
            },
            None => None,
        };
        let slot_dims = self.slots.get(i).map(|s| (s.w, s.h)).ok_or(GpuLost)?;
        let (ow, oh) = map_v.map_or(slot_dims, |m| m.0);
        let nr_on = u.nrv[3] > 0.0;
        if let Some(s) = self.slots.get_mut(i) {
            if s.out.as_ref().is_none_or(|o| (o.w, o.h) != (ow, oh)) {
                s.out = Some(make_target(&self.device, (ow, oh), OUT, 4));
            }
            if nr_on && s.nr.is_none() {
                let rt =
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
                s.nr = Some(std::array::from_fn(|_| {
                    self.device
                        .create_texture(&wgpu::TextureDescriptor {
                            label: None,
                            size: wgpu::Extent3d {
                                width: s.w,
                                height: s.h,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: NRF,
                            usage: rt,
                            view_formats: &[],
                            texture_binding_view_dimension: None,
                        })
                        .create_view(&Default::default())
                }));
            }
        }
        let s = self.slots.get(i).ok_or(GpuLost)?;
        let out = s.out.as_ref().ok_or(GpuLost)?;
        let (d, q) = (&self.device, &self.queue);
        let lut_v = lut.and(self.lut.as_ref().map(|c| &c.1));
        let mask_v = mask.and(self.mask.as_ref().map(|c| &c.1));
        let curves_v = a.curves.and(self.curves.as_ref().map(|c| &c.1));
        let haze_v = a.haze.and(self.haze.as_ref().map(|c| &c.2));
        let masks_v = self.masks.as_ref().map_or(&self.dummy_a, |m| &m.view);
        let cell_v = |c: &[u32]| {
            let data: Vec<u8> = c.iter().flat_map(|v| v.to_le_bytes()).collect();
            texture(
                d,
                q,
                (c.len() as u32, 1, 1),
                wgpu::TextureFormat::R32Uint,
                &data,
                4,
            )
        };
        let (cx, cy) = match cells {
            Some((x, y)) => (Some(cell_v(x)), Some(cell_v(y))),
            None => (None, None),
        };
        q.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(u));
        let group3 = |t0: &wgpu::TextureView, t1: &wgpu::TextureView, t2: &wgpu::TextureView| {
            let tv = wgpu::BindingResource::TextureView;
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.ubuf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: tv(t0),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: tv(t1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: tv(lut_v.unwrap_or(&self.dummy_3d)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: tv(cx.as_ref().unwrap_or(&self.dummy_u)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: tv(cy.as_ref().unwrap_or(&self.dummy_u)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: tv(curves_v.unwrap_or(&self.dummy_f)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: tv(t2),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: tv(haze_v.unwrap_or(&self.dummy_f)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: tv(masks_v),
                    },
                ],
            })
        };
        let group = |t0: &wgpu::TextureView, t1: &wgpu::TextureView| group3(t0, t1, &self.dummy_f);
        let dummy = &self.dummy_f;
        let (clarity, sharpen) = (u.dims[2] > 0, u.ex[0] > 0.0);
        // `nr`: planes into n0, then each level reads (planes, bands) from one pair and writes the
        // other; the scene pass reads the last pair. Planes made with the same input are read again.
        let nr_key = nr_on.then(|| u.nr_key());
        let nr_kept = nr_key.is_some() && s.nr_done == nr_key;
        let mut nr_passes = Vec::new();
        let mut scene_group = group(&s.src, mask_v.unwrap_or(dummy));
        if let (true, Some([n0, n1, a0, a1])) = (nr_on, s.nr.as_ref()) {
            if !nr_kept {
                nr_passes.push((&self.nr_in, group(&s.src, dummy), [n0, n0]));
            }
            let (mut cur, mut nxt) = ((n0, a0), (n1, a1));
            for pipe in self.nr_lv.iter().take(u.nrv[3] as usize) {
                if !nr_kept {
                    nr_passes.push((pipe, group(cur.0, cur.1), [nxt.0, nxt.1]));
                }
                std::mem::swap(&mut cur, &mut nxt);
            }
            scene_group = group3(cur.0, mask_v.unwrap_or(dummy), cur.1);
        }
        let mut passes = vec![(&self.scene, scene_group, &s.a)];
        if clarity {
            passes.push((&self.blur_h, group(&s.a, dummy), &s.b));
            passes.push((&self.blur_v, group(&s.b, dummy), &s.c));
        }
        let blur = if clarity { &s.c } else { dummy };
        // Stage 4 ends in the output, or, with a map, in a float texture the resample reads
        // (the rectangle's textures a, b, c are reused; none is read by the pass that writes it).
        let float = &self.display_h;
        let last = if sharpen {
            passes.push((&self.style, group(&s.a, blur), &s.b));
            passes.push((&self.sh_h, group(&s.b, dummy), &s.a));
            passes.push((&self.sh_v, group(&s.a, dummy), &s.c));
            match map_v {
                Some(_) => passes.push((&self.final_h, group(&s.b, &s.c), &s.a)),
                None => passes.push((&self.final_o, group(&s.b, &s.c), &out.view)),
            }
            &s.a
        } else {
            match map_v {
                Some(_) => passes.push((float, group(&s.a, blur), &s.b)),
                None => passes.push((&self.display_o, group(&s.a, blur), &out.view)),
            }
            &s.b
        };
        if let Some((_, map)) = map_v {
            passes.push((&self.geo, group(last, map), &out.view));
        }

        let mut enc = d.create_command_encoder(&Default::default());
        for (i, (pipe, group, [t, a])) in nr_passes.iter().enumerate() {
            let att = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            // The first pass (`fs_nr_in`) has one target; each level writes planes and bands.
            let both = [att(*t), att(*a)];
            let one = [att(*t)];
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: if i == 0 { &one } else { &both },
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, group, &[]);
            rp.draw(0..3, 0..1);
        }
        for (pipe, group, target) in &passes {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, group, &[]);
            rp.draw(0..3, 0..1);
        }
        let n_passes = passes.len() + nr_passes.len();
        let rows = read_back(d, q, &self.failed, enc, out, 4);
        self.last_passes = n_passes;
        // After a failure the engine drops this `Gpu`, so nothing reads planes that were not drawn.
        if let (Some(_), Some(s)) = (nr_key, self.slots.get_mut(i)) {
            s.nr_done = nr_key;
        }
        rows
    }

    /// Passes the last `draw` ran.
    pub(super) fn last_passes(&self) -> usize {
        self.last_passes
    }

    /// Test probe (S02-A35): run `fs_probe` over `texels` (`comps` u32 per texel, 1 or 4, a
    /// `w × h` grid) and return the first u32 of each result texel. `noise` = true treats a texel
    /// as `(seed low, seed high, x, y)` and returns the shader's `noise` bits; false returns the
    /// texel's first component as the shader reads it.
    pub(super) fn probe(
        &mut self,
        noise: bool,
        texels: &[u32],
        (w, h): (u32, u32),
    ) -> Result<Vec<u32>, GpuLost> {
        let comps = if noise { 4 } else { 1 };
        let input = texture(
            &self.device,
            &self.queue,
            (w, h, 1),
            if noise {
                wgpu::TextureFormat::Rgba32Uint
            } else {
                wgpu::TextureFormat::R32Uint
            },
            &texels
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<u8>>(),
            4 * comps,
        );
        let uni = Uni {
            seed: [0, 0, 0, u32::from(noise)],
            ..Uni::default()
        };
        self.queue
            .write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&uni));
        let out = make_target(&self.device, (w, h), wgpu::TextureFormat::R32Uint, 4);
        let d = &self.device;
        let tv = wgpu::BindingResource::TextureView;
        let entry = |binding, r| wgpu::BindGroupEntry {
            binding,
            resource: r,
        };
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                entry(0, self.ubuf.as_entire_binding()),
                entry(1, tv(&self.dummy_f)),
                entry(2, tv(&self.dummy_f)),
                entry(3, tv(&self.dummy_3d)),
                entry(4, tv(&input)),
                entry(5, tv(&self.dummy_u)),
                entry(6, tv(&self.dummy_f)),
                entry(7, tv(&self.dummy_f)),
                entry(8, tv(&self.dummy_f)),
                entry(9, tv(&self.dummy_a)),
            ],
        });
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &out.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.probe);
            rp.set_bind_group(0, &group, &[]);
            rp.draw(0..3, 0..1);
        }
        let bytes = read_back(d, &self.queue, &self.failed, enc, &out, 4)?;
        Ok(bytes
            .chunks_exact(4)
            .filter_map(|c| c.try_into().ok().map(u32::from_le_bytes))
            .collect())
    }
}

/// An `rgba8unorm` (or other `bytes`-per-texel) render target with its readback buffer.
fn make_target(
    d: &wgpu::Device,
    (w, h): (u32, u32),
    format: wgpu::TextureFormat,
    bytes: u32,
) -> Out {
    let tex = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    Out {
        w,
        h,
        view: tex.create_view(&Default::default()),
        tex,
        rb: d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bpr(w, bytes) * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
    }
}

/// Copy `out` to its buffer, submit `enc`, wait, and return the rows of `w · bytes` bytes.
fn read_back(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    failed: &AtomicBool,
    mut enc: wgpu::CommandEncoder,
    out: &Out,
    bytes: u32,
) -> Result<Vec<u8>, GpuLost> {
    let row = bpr(out.w, bytes);
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &out.tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &out.rb,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(out.h),
            },
        },
        wgpu::Extent3d {
            width: out.w,
            height: out.h,
            depth_or_array_layers: 1,
        },
    );
    crate::failpoint!("preview.gpu_fail", GpuLost);
    q.submit([enc.finish()]);
    let mapped = Arc::new(Mutex::new(None));
    let m2 = mapped.clone();
    let slice = out.rb.slice(..);
    slice.map_async(wgpu::MapMode::Read, move |r| {
        *m2.lock().unwrap_or_else(|p| p.into_inner()) = Some(r.is_ok());
    });
    // ponytail: an unbounded wait; a hung driver hangs this render (and the session's lane)
    // with no timeout. Upgrade: `PollType::Wait` with a timeout, treated as GPU lost.
    let polled = d.poll(wgpu::PollType::wait_indefinitely());
    let ok = *mapped.lock().unwrap_or_else(|p| p.into_inner()) == Some(true);
    if polled.is_err() || !ok || failed.load(Ordering::SeqCst) {
        return Err(GpuLost);
    }
    let rows = {
        let view = slice.get_mapped_range().map_err(|_| GpuLost)?;
        let w = (out.w * bytes) as usize;
        // Room for the frame's IPC header too (`FRAME_HEADER`), so the app never reallocates.
        let mut rows = Vec::with_capacity(w * out.h as usize + super::FRAME_HEADER);
        for r in view.chunks(row as usize).take(out.h as usize) {
            rows.extend_from_slice(r.get(..w).unwrap_or_default());
        }
        rows
    };
    out.rb.unmap();
    Ok(rows)
}

/// What `Gpu::draw` runs: the uploaded rectangle `key` and the per-render inputs.
pub(super) struct Draw<'a> {
    pub key: &'a Key,
    pub u: &'a Uni,
    pub lut: Option<(&'a str, &'a Lut)>,
    pub mask: Option<(u64, &'a [f32])>,
    /// The dehaze map of the decode at the white balance in use, when `detail.dehaze` is on.
    pub haze: Option<(u64, &'a Arc<crate::render::HazeMap>)>,
    pub cells: Option<(&'a [u32], &'a [u32])>,
    pub curves: Option<&'a CurveTex>,
    /// Stage 5: the map set with `set_map`, when the geometry moves pixels.
    pub geo: Option<&'a GeoKey>,
}

/// An empty texture for `n` mask grids of `w × h`.
fn mask_texture(d: &wgpu::Device, w: u32, h: u32, n: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let t = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: n,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    // One layer alone would be seen as a plain 2D texture.
    let view = t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (t, view)
}

/// A sampled texture filled with `data` (`bpp` bytes per texel); 3D for `Rgba32Float` (the LUT).
fn texture(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    (w, h, depth): (u32, u32, u32),
    format: wgpu::TextureFormat,
    data: &[u8],
    bpp: u32,
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: depth,
    };
    let t = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: if depth > 1 || format == wgpu::TextureFormat::Rgba32Float {
            wgpu::TextureDimension::D3
        } else {
            wgpu::TextureDimension::D2
        },
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    q.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &t,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * bpp),
            rows_per_image: Some(h),
        },
        size,
    );
    t.create_view(&Default::default())
}

#[cfg(test)]
mod tests {
    use super::f16_bits;

    #[test]
    fn f16_rounding() {
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_bits(65504.0), 0x7bff);
        assert_eq!(f16_bits(1e6), 0x7c00);
        assert_eq!(f16_bits(5.960_464_5e-8), 1); // smallest subnormal
        assert_eq!(f16_bits(1.0 + 1.0 / 2048.0), 0x3c00); // half ulp (1/2048) tie → even, down
        assert_eq!(f16_bits(1.0 + 3.0 / 2048.0), 0x3c02); // tie → even (up)
        assert_eq!(f16_bits(1.0 + 3.0 / 4096.0), 0x3c01); // 0.75 ulp → nearest
    }
}
