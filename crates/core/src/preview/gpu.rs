// SPDX-License-Identifier: GPL-3.0-or-later
//! wgpu path of the preview (S03 §2.12): S02 stages 2–4 as four fragment passes over the
//! uploaded rectangle (`rgba16float`), written as `rgba8unorm` and read back. Device setup,
//! formats and readback follow spike K1 (`spikes/src/bin/k1.rs`).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::look::Params;
use crate::lut::Lut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const WGSL: &str = include_str!("../shaders/preview.wgsl");
const HALF: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Uploaded rectangles kept (the main view and the histogram or hover render).
const SLOTS: usize = 2;

/// Device lost, or a shader, pipeline or validation failure (S03 §2.4).
pub(super) struct GpuLost;

/// Upload identity: decode generation, level size and the rectangle.
pub(super) type Key = (u64, [usize; 6]);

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
    geo: [f32; 4],
    grain: [f32; 4],
    dims: [i32; 4],
    seed: [u32; 4],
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
}

impl Uni {
    /// The per-render constants, computed on the CPU exactly as `render::develop_region` does.
    pub(super) fn new(i: &UniIn) -> Uni {
        let p = i.p;
        let wb = crate::render::wb_gains(p.temp, p.tint);
        let auto = p.wb_auto.unwrap_or([1.0; 3]);
        let wb = [wb[0] * auto[0], wb[1] * auto[1], wb[2] * auto[2]];
        let sig = crate::render::Sigmoid::new(p.contrast, p.skew);
        let hsl_on = p.hsl.iter().any(|a| a.iter().any(|&v| v != 0.0));
        let split = crate::render::split_colours(&p.split);
        let (sh, hi, bal) = split.unwrap_or(([0.0; 3], [0.0; 3], 0.0));
        let lut_s = match i.lut {
            Some(_) => p.lut_strength.clamp(0.0, 1.5),
            None => 0.0,
        };
        let mut hsl = [[0f32; 4]; 8];
        for (d, s) in hsl.iter_mut().zip(&p.hsl) {
            *d = [s[0], s[1], s[2], 0.0];
        }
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
        }
    }
}

/// One uploaded rectangle with its intermediates and readback buffer.
struct Slot {
    key: Key,
    w: u32,
    h: u32,
    src: wgpu::TextureView,
    a: wgpu::TextureView,
    b: wgpu::TextureView,
    c: wgpu::TextureView,
    out: wgpu::Texture,
    out_view: wgpu::TextureView,
    rb: wgpu::Buffer,
}

pub(super) struct Gpu {
    name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    bgl: wgpu::BindGroupLayout,
    scene: wgpu::RenderPipeline,
    blur_h: wgpu::RenderPipeline,
    blur_v: wgpu::RenderPipeline,
    display: wgpu::RenderPipeline,
    ubuf: wgpu::Buffer,
    /// 1×1 stand-ins for unused bindings.
    dummy_f: wgpu::TextureView,
    dummy_3d: wgpu::TextureView,
    dummy_u: wgpu::TextureView,
    failed: Arc<AtomicBool>,
    slots: Vec<Slot>,
    /// The last baked LUT, by identity (preset key and LUT file).
    lut: Option<(String, wgpu::TextureView)>,
    /// The last subject mask, by decode generation (one mask per decode).
    mask: Option<(u64, wgpu::TextureView)>,
}

fn bpr(w: u32) -> u32 {
    (w * 4).div_ceil(256) * 256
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
        let (scene, blur_h, blur_v, display) = (
            pipe("fs_scene", HALF),
            pipe("fs_blur_h", HALF),
            pipe("fs_blur_v", HALF),
            pipe("fs_display", OUT),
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
            device,
            queue,
            bgl,
            scene,
            blur_h,
            blur_v,
            display,
            ubuf,
            failed,
            slots: Vec::new(),
            lut: None,
            mask: None,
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
        let out = target(
            OUT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let slot = Slot {
            key,
            w,
            h,
            src,
            a: view(target(HALF, rt)),
            b: view(target(HALF, rt)),
            c: view(target(HALF, rt)),
            out_view: out.create_view(&Default::default()),
            out,
            rb: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (bpr(w) * h) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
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
    }

    /// Run the passes on the uploaded `key` and read the RGBA8 result back. `lut` and `mask`
    /// carry their identity; the textures are baked again only when it changes.
    pub(super) fn draw(
        &mut self,
        key: &Key,
        u: &Uni,
        lut: Option<(&str, &Lut)>,
        mask: Option<(u64, &[f32])>,
        cells: Option<(&[u32], &[u32])>,
    ) -> Result<Vec<u8>, GpuLost> {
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
        let Some(s) = self.slots.iter().find(|s| &s.key == key) else {
            return Err(GpuLost);
        };
        let (d, q) = (&self.device, &self.queue);
        let lut_v = lut.and(self.lut.as_ref().map(|c| &c.1));
        let mask_v = mask.and(self.mask.as_ref().map(|c| &c.1));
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
        let group = |t0: &wgpu::TextureView, t1: &wgpu::TextureView| {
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
                ],
            })
        };
        let clarity = u.dims[2] > 0;
        let mut passes = vec![(
            &self.scene,
            group(&s.src, mask_v.unwrap_or(&self.dummy_f)),
            &s.a,
        )];
        if clarity {
            passes.push((&self.blur_h, group(&s.a, &self.dummy_f), &s.b));
            passes.push((&self.blur_v, group(&s.b, &self.dummy_f), &s.c));
        }
        let blur = if clarity { &s.c } else { &self.dummy_f };
        passes.push((&self.display, group(&s.a, blur), &s.out_view));

        let mut enc = d.create_command_encoder(&Default::default());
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
        let row = bpr(s.w);
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &s.out,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &s.rb,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(s.h),
                },
            },
            wgpu::Extent3d {
                width: s.w,
                height: s.h,
                depth_or_array_layers: 1,
            },
        );
        crate::failpoint!("preview.gpu_fail", GpuLost);
        q.submit([enc.finish()]);
        let mapped = Arc::new(Mutex::new(None));
        let m2 = mapped.clone();
        let slice = s.rb.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            *m2.lock().unwrap_or_else(|p| p.into_inner()) = Some(r.is_ok());
        });
        // ponytail: an unbounded wait; a hung driver hangs this render (and the session's lane)
        // with no timeout. Upgrade: `PollType::Wait` with a timeout, treated as GPU lost.
        let polled = d.poll(wgpu::PollType::wait_indefinitely());
        let ok = *mapped.lock().unwrap_or_else(|p| p.into_inner()) == Some(true);
        if polled.is_err() || !ok || self.failed.load(Ordering::SeqCst) {
            return Err(GpuLost);
        }
        let out = {
            let view = slice.get_mapped_range().map_err(|_| GpuLost)?;
            let w = s.w as usize * 4;
            let mut out = Vec::with_capacity(w * s.h as usize);
            for r in view.chunks(row as usize).take(s.h as usize) {
                out.extend_from_slice(r.get(..w).unwrap_or_default());
            }
            out
        };
        s.rb.unmap();
        Ok(out)
    }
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
