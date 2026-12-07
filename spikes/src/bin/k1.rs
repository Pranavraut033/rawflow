// SPDX-License-Identifier: GPL-3.0-or-later
//! K1: same 4-step chain (exposure, bilateral NR, unsharp, tone curve + sRGB) on CPU (f32 + rayon)
//! and GPU (wgpu fragment shaders). Usage: k1 [--fmt rgba16float|rgba32float] | k1 --self-test
//! Writes spikes/out/k1.json. Input: synthetic, or first ARW in $RAWFLOW_SAMPLES.

use rayon::prelude::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

const W: usize = 1600;
const H: usize = 1067;
const WGSL: &str = r#"
struct U { ev: f32, w: i32, h: i32, pad: i32, k: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var lut: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}
fn ld(t: texture_2d<f32>, p: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0, 0), vec2<i32>(u.w - 1, u.h - 1));
    return textureLoad(t, q, 0).rgb;
}
fn luma(c: vec3<f32>) -> f32 { return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b; }
fn kw(d: i32) -> f32 { return u.k[abs(d)]; }

@fragment fn fs_exposure(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    return vec4<f32>(ld(t0, p) * exp2(u.ev), 1.0);
}
@fragment fn fs_bilateral(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let yp = luma(ld(t0, p));
    var sw = 0.0;
    var acc = vec3<f32>(0.0, 0.0, 0.0);
    for (var dy = -2; dy <= 2; dy++) {
        for (var dx = -2; dx <= 2; dx++) {
            let q = ld(t0, p + vec2<i32>(dx, dy));
            let d = luma(q) - yp;
            let w = exp(-f32(dx * dx + dy * dy) / 4.5) * exp(-(d * d) / 0.02);
            sw += w;
            acc += w * q;
        }
    }
    return vec4<f32>(acc / sw, 1.0);
}
@fragment fn fs_blur_h(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var acc = vec3<f32>(0.0, 0.0, 0.0);
    for (var o = -3; o <= 3; o++) { acc += kw(o) * ld(t0, p + vec2<i32>(o, 0)); }
    return vec4<f32>(acc, 1.0);
}
@fragment fn fs_unsharp(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var acc = vec3<f32>(0.0, 0.0, 0.0);
    for (var o = -3; o <= 3; o++) { acc += kw(o) * ld(t0, p + vec2<i32>(0, o)); }
    let x = ld(t1, p);
    return vec4<f32>(x + 0.6 * (x - acc), 1.0);
}
fn tone(v: f32) -> f32 {
    let c = clamp(v, 0.0, 1.0);
    let t = c * 1023.0;
    let i = i32(floor(t));
    let a = textureLoad(lut, vec2<i32>(i, 0), 0).r;
    let b = textureLoad(lut, vec2<i32>(min(i + 1, 1023), 0), 0).r;
    let y = a + (b - a) * (t - f32(i));
    return select(1.055 * pow(y, 1.0 / 2.4) - 0.055, 12.92 * y, y <= 0.0031308);
}
@fragment fn fs_tone(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = ld(t0, vec2<i32>(pos.xy));
    return vec4<f32>(tone(c.r), tone(c.g), tone(c.b), 1.0);
}
"#;

// ---------- input ----------

fn synth(w: usize, h: usize) -> Vec<[f32; 3]> {
    let mut s: u32 = 1;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32, y as f32);
            let mut p = [xf / w as f32, yf / h as f32, 0.5 + 0.5 * (xf * 0.05).sin() * (yf * 0.05).sin()];
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 8) as f32 / 16777216.0 * 0.1;
            for c in &mut p {
                *c *= 0.5 + n;
            }
            if x % 200 < 4 {
                p = [0.9; 3];
            }
            out.push(p);
        }
    }
    out
}

/// First ARW in `dir` (sorted by name) -> linear RGB (rawler develop minus gamma), box-downscaled to 1600 wide.
fn load_arw(dir: &str) -> (String, usize, usize, Vec<[f32; 3]>) {
    use rawler::decoders::RawDecodeParams;
    use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
    use rawler::rawsource::RawSource;
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    files.sort();
    let f = files.first().expect("no .ARW in RAWFLOW_SAMPLES");
    let src = RawSource::new(f).unwrap();
    let dec = rawler::get_decoder(&src).unwrap();
    let raw = dec.raw_image(&src, &RawDecodeParams::default(), false).unwrap();
    let linear = RawDevelop::new_with(&[
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::CropActiveArea,
        ProcessingStep::WhiteBalance,
        ProcessingStep::Calibrate,
        ProcessingStep::CropDefault,
    ]);
    let img = linear.develop_intermediate(&raw).unwrap();
    let Intermediate::ThreeColor(px) = &img else { panic!("not 3-colour") };
    let (sw, sh) = (img.dim().w, img.dim().h);
    let (dw, dh) = (W, (sh * W + sw / 2) / sw);
    let (fx, fy) = (sw as f32 / dw as f32, sh as f32 / dh as f32);
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let (y0, y1) = ((y as f32 * fy) as usize, (((y + 1) as f32 * fy) as usize).clamp(1, sh));
        for x in 0..dw {
            let (x0, x1) = ((x as f32 * fx) as usize, (((x + 1) as f32 * fx) as usize).clamp(1, sw));
            let (y1, x1) = (y1.max(y0 + 1), x1.max(x0 + 1));
            let mut a = [0f32; 3];
            for yy in y0..y1.min(sh) {
                for xx in x0..x1.min(sw) {
                    for c in 0..3 {
                        a[c] += px.data[yy * sw + xx][c];
                    }
                }
            }
            let n = ((y1.min(sh) - y0) * (x1.min(sw) - x0)) as f32;
            out.push(a.map(|v| v / n));
        }
    }
    (f.file_name().unwrap().to_string_lossy().into_owned(), dw, dh, out)
}

// ---------- shared constants ----------

fn make_lut() -> Vec<f32> {
    (0..1024)
        .map(|i| {
            let x = i as f64 / 1023.0;
            (x - 0.08 * (2.0 * std::f64::consts::PI * x).sin()).clamp(0.0, 1.0) as f32
        })
        .collect()
}

/// Gaussian sigma 1, offsets 0..=3 (symmetric), normalised over the 7 taps.
fn make_k() -> [f32; 4] {
    let g: Vec<f32> = (0..4).map(|d| (-((d * d) as f32) / 2.0).exp()).collect();
    let sum = g[0] + 2.0 * (g[1] + g[2] + g[3]);
    [g[0] / sum, g[1] / sum, g[2] / sum, g[3] / sum]
}

// ---------- CPU ----------

fn map_px(w: usize, h: usize, f: impl Fn(i32, i32) -> [f32; 3] + Sync) -> Vec<[f32; 3]> {
    let mut o = vec![[0f32; 3]; w * h];
    o.par_chunks_mut(w).enumerate().for_each(|(y, r)| {
        for (x, p) in r.iter_mut().enumerate() {
            *p = f(x as i32, y as i32);
        }
    });
    o
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn cpu_chain(src: &[[f32; 3]], w: usize, h: usize, ev: f32, lut: &[f32], k: &[f32; 4]) -> Vec<u8> {
    let (wi, hi) = (w as i32, h as i32);
    let ld = |img: &[[f32; 3]], x: i32, y: i32| img[y.clamp(0, hi - 1) as usize * w + x.clamp(0, wi - 1) as usize];
    let g = ev.exp2();
    let a = map_px(w, h, |x, y| ld(src, x, y).map(|v| v * g));
    // ponytail: exp() evaluated per tap like the shader (no hoisted weight table) to keep the maths identical.
    let b = map_px(w, h, |x, y| {
        let yp = luma(ld(&a, x, y));
        let (mut sw, mut acc) = (0f32, [0f32; 3]);
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let q = ld(&a, x + dx, y + dy);
                let d = luma(q) - yp;
                let wt = (-((dx * dx + dy * dy) as f32) / 4.5).exp() * (-(d * d) / 0.02).exp();
                sw += wt;
                for c in 0..3 {
                    acc[c] += wt * q[c];
                }
            }
        }
        acc.map(|v| v / sw)
    });
    let bh = map_px(w, h, |x, y| {
        let mut acc = [0f32; 3];
        for o in -3i32..=3 {
            let q = ld(&b, x + o, y);
            for c in 0..3 {
                acc[c] += k[o.unsigned_abs() as usize] * q[c];
            }
        }
        acc
    });
    let u = map_px(w, h, |x, y| {
        let mut acc = [0f32; 3];
        for o in -3i32..=3 {
            let q = ld(&bh, x, y + o);
            for c in 0..3 {
                acc[c] += k[o.unsigned_abs() as usize] * q[c];
            }
        }
        let xv = ld(&b, x, y);
        [0, 1, 2].map(|c| xv[c] + 0.6 * (xv[c] - acc[c]))
    });
    let tone = |v: f32| {
        let t = v.clamp(0.0, 1.0) * 1023.0;
        let i = t.floor() as usize;
        let (la, lb) = (lut[i], lut[(i + 1).min(1023)]);
        let y = la + (lb - la) * (t - i as f32);
        let e = if y <= 0.0031308 { 12.92 * y } else { 1.055 * y.powf(1.0 / 2.4) - 0.055 };
        (e * 255.0 + 0.5).floor() as u8
    };
    let mut out = vec![0u8; w * h * 4];
    out.par_chunks_mut(4).zip(u.par_iter()).for_each(|(o, p)| {
        o.copy_from_slice(&[tone(p[0]), tone(p[1]), tone(p[2]), 255]);
    });
    out
}

// ---------- GPU ----------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uni {
    ev: f32,
    w: i32,
    h: i32,
    pad: i32,
    k: [f32; 4],
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    w: u32,
    h: u32,
    k: [f32; 4],
    ubuf: wgpu::Buffer,
    pipes: Vec<wgpu::RenderPipeline>,
    groups: Vec<wgpu::BindGroup>,
    views: Vec<wgpu::TextureView>, // intermediates for passes 1..=4, then the 8-bit output
    out_tex: wgpu::Texture,
    rb: wgpu::Buffer,
}

fn tex(d: &wgpu::Device, w: u32, h: u32, f: wgpu::TextureFormat, u: wgpu::TextureUsages) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: f,
        usage: u,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn upload(q: &wgpu::Queue, t: &wgpu::Texture, w: u32, h: u32, bpp: u32, data: &[u8]) {
    q.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

impl Gpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, w: usize, h: usize, fmt: wgpu::TextureFormat, src: &[[f32; 3]], lut: &[f32]) -> Gpu {
        let (device, queue) = (device.clone(), queue.clone());
        let (w, h) = (w as u32, h as u32);
        let tb = wgpu::TextureUsages::TEXTURE_BINDING;
        let src_t = tex(&device, w, h, wgpu::TextureFormat::Rgba32Float, tb | wgpu::TextureUsages::COPY_DST);
        let rgba: Vec<f32> = src.iter().flat_map(|p| [p[0], p[1], p[2], 1.0]).collect();
        upload(&queue, &src_t, w, h, 16, bytemuck::cast_slice(&rgba));
        let lut_t = tex(&device, 1024, 1, wgpu::TextureFormat::R32Float, tb | wgpu::TextureUsages::COPY_DST);
        upload(&queue, &lut_t, 1024, 1, 4, bytemuck::cast_slice(lut));
        let v = |t: &wgpu::Texture| t.create_view(&Default::default());
        let rt = tb | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let (ta, tb_, tc) = (tex(&device, w, h, fmt, rt), tex(&device, w, h, fmt, rt), tex(&device, w, h, fmt, rt));
        let out_tex = tex(&device, w, h, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let (sv, lv, av, bv, cv) = (v(&src_t), v(&lut_t), v(&ta), v(&tb_), v(&tc));

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let tx = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(1, tx),
                entry(2, tx),
                entry(3, tx),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
        let pipes: Vec<_> = [
            ("fs_exposure", fmt),
            ("fs_bilateral", fmt),
            ("fs_blur_h", fmt),
            ("fs_unsharp", fmt),
            ("fs_tone", wgpu::TextureFormat::Rgba8Unorm),
        ]
        .iter()
        .map(|(fs, f)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some((*f).into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        })
        .collect();

        let k = make_k();
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Uni>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // (t0, t1) per pass: exposure src; bilateral A; blur_h B; unsharp (A, B); tone C.
        let inputs = [(&sv, &sv), (&av, &av), (&bv, &bv), (&av, &bv), (&cv, &cv)];
        let groups = inputs
            .iter()
            .map(|(t0, t1)| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(t0) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(t1) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&lv) },
                    ],
                })
            })
            .collect();
        let rb = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (Self::bpr(w) * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // pass targets: B? no: exposure->A, bilateral->B, blur_h->A, unsharp->C, tone->out
        let views = vec![av.clone(), bv, av, cv, v(&out_tex)];
        Gpu { device, queue, w, h, k, ubuf, pipes, groups, views, out_tex, rb }
    }

    fn bpr(w: u32) -> u32 {
        (w * 4).div_ceil(256) * 256
    }

    /// One slider step: uniform, encode, submit, block until done; optionally read the 8-bit RGBA back.
    fn step(&self, ev: f32, readback: bool) -> Option<Vec<u8>> {
        let u = Uni { ev, w: self.w as i32, h: self.h as i32, pad: 0, k: self.k };
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&u));
        let mut enc = self.device.create_command_encoder(&Default::default());
        for i in 0..5 {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.views[i],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.pipes[i]);
            rp.set_bind_group(0, &self.groups[i], &[]);
            rp.draw(0..3, 0..1);
        }
        let bpr = Self::bpr(self.w);
        if readback {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &self.out_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.rb,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(self.h) },
                },
                wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 },
            );
        }
        self.queue.submit([enc.finish()]);
        let done = Arc::new(AtomicBool::new(false));
        let d2 = done.clone();
        self.queue.on_submitted_work_done(move || d2.store(true, Ordering::SeqCst));
        let slice = self.rb.slice(..);
        if readback {
            slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        assert!(done.load(Ordering::SeqCst), "work-done callback not fired after poll(wait)");
        if !readback {
            return None;
        }
        let view = slice.get_mapped_range().unwrap();
        let (rowb, bprs) = (self.w as usize * 4, bpr as usize);
        let mut out = Vec::with_capacity(rowb * self.h as usize);
        for r in 0..self.h as usize {
            out.extend_from_slice(&view[r * bprs..r * bprs + rowb]);
        }
        drop(view);
        self.rb.unmap();
        Some(out)
    }
}

// ---------- measuring ----------

fn stats(mut v: Vec<f64>) -> Value {
    assert_eq!(v.len(), 100);
    v.sort_by(|a, b| a.total_cmp(b));
    json!({"min_ms": v[0], "median_ms": (v[49] + v[50]) / 2.0, "p95_ms": v[94], "max_ms": v[99]})
}

/// 5 untimed warm-up steps, then 100 timed ones with ev = -1 + 2i/99.
fn timed(mut f: impl FnMut(f32)) -> Value {
    let ev = |i: usize| -1.0 + 2.0 * i as f32 / 99.0;
    for i in 0..5 {
        f(ev(i));
    }
    stats(
        (0..100)
            .map(|i| {
                let t = Instant::now();
                f(ev(i));
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect(),
    )
}

fn diff(a: &[u8], b: &[u8]) -> (u32, u64, [u64; 4]) {
    let (mut max, mut sum, mut cnt) = (0u32, 0u64, [0u64; 4]);
    for (pa, pb) in a.chunks(4).zip(b.chunks(4)) {
        for c in 0..3 {
            let d = (pa[c] as i32 - pb[c] as i32).unsigned_abs();
            max = max.max(d);
            sum += d as u64;
            cnt[(d as usize).min(3)] += 1;
        }
    }
    (max, sum, cnt)
}

fn counts(c: [u64; 4]) -> Value {
    json!({"diff_0": c[0], "diff_1": c[1], "diff_2": c[2], "diff_gt2": c[3]})
}

fn new_ctx() -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).map_err(|e| e.to_string())?;
    let (d, q) = pollster::block_on(adapter.request_device(&Default::default())).map_err(|e| e.to_string())?;
    Ok((adapter, d, q))
}

fn self_test() {
    let (w, h) = (64, 64);
    let (src, lut, k) = (synth(w, h), make_lut(), make_k());
    let (a, b) = (cpu_chain(&src, w, h, 0.0, &lut, &k), cpu_chain(&src, w, h, 0.0, &lut, &k));
    assert_eq!(a, b, "CPU output not deterministic");
    assert_eq!(a.len(), w * h * 4);
    match new_ctx() {
        Ok((_, d, q)) => {
            let g = Gpu::new(&d, &q, w, h, wgpu::TextureFormat::Rgba16Float, &src, &lut);
            assert_eq!(g.step(0.0, true).unwrap().len(), a.len());
        }
        Err(e) => eprintln!("no adapter, GPU part skipped: {e}"),
    }
    println!("self-test ok");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--self-test") {
        return self_test();
    }
    let fmt_of = |s: &str| match s {
        "rgba16float" => wgpu::TextureFormat::Rgba16Float,
        "rgba32float" => wgpu::TextureFormat::Rgba32Float,
        _ => panic!("--fmt must be rgba16float or rgba32float"),
    };
    let main_fmt = args.iter().position(|a| a == "--fmt").map_or("rgba16float", |i| args[i + 1].as_str());

    let (input, w, h, src) = match std::env::var("RAWFLOW_SAMPLES") {
        Ok(d) => load_arw(&d),
        Err(_) => ("synthetic".to_string(), W, H, synth(W, H)),
    };
    let (lut, k) = (make_lut(), make_k());
    let mut notes: Vec<String> = vec![
        "median_ms = mean of the 50th and 51st sorted values; p95_ms = 95th sorted value (index 94)".into(),
        "CPU bilateral evaluates both exp() per tap like the shader (no hoisted spatial-weight table)".into(),
        "gpu_render and gpu_render_readback use --fmt (default rgba16float); gpu_render_rgba32float is render-only with rgba32float intermediates".into(),
        "diff counts are per channel value (R,G,B of every pixel), compared against the CPU 8-bit output".into(),
        "GPU step ends with queue.on_submitted_work_done + device.poll(wait_indefinitely); callback asserted fired".into(),
        "each pass clears its target (LoadOp::Clear) before the full-screen triangle".into(),
    ];
    notes.push(format!("main --fmt = {main_fmt}"));

    // CPU
    let cpu = timed(|ev| {
        std::hint::black_box(cpu_chain(&src, w, h, ev, &lut, &k));
    });

    // GPU setup (adapter + device + shaders/pipelines + source upload), main format
    let t = Instant::now();
    let (adapter, device, queue) = new_ctx().expect("no GPU adapter");
    let g_main = Gpu::new(&device, &queue, w, h, fmt_of(main_fmt), &src, &lut);
    let gpu_setup_ms = t.elapsed().as_secs_f64() * 1e3;
    let info = adapter.get_info();

    let gpu_render = timed(|ev| {
        g_main.step(ev, false);
    });
    let gpu_render_readback = timed(|ev| {
        std::hint::black_box(g_main.step(ev, true).unwrap());
    });
    let g32 = Gpu::new(&device, &queue, w, h, wgpu::TextureFormat::Rgba32Float, &src, &lut);
    let gpu_render_rgba32float = timed(|ev| {
        g32.step(ev, false);
    });

    // 8-bit difference vs CPU at ev -1, 0, +1, both formats
    let g16 = Gpu::new(&device, &queue, w, h, wgpu::TextureFormat::Rgba16Float, &src, &lut);
    let mut diff_json = serde_json::Map::new();
    for (name, g) in [("rgba16float", &g16), ("rgba32float", &g32)] {
        let (mut max, mut sum, mut cnt, mut per_ev) = (0u32, 0u64, [0u64; 4], vec![]);
        for ev in [-1.0f32, 0.0, 1.0] {
            let (c, gp) = (cpu_chain(&src, w, h, ev, &lut, &k), g.step(ev, true).unwrap());
            assert_eq!(c.len(), gp.len());
            let (m, s, n) = diff(&c, &gp);
            per_ev.push(json!({"ev": ev, "max": m, "mean": s as f64 / (w * h * 3) as f64, "counts": counts(n)}));
            max = max.max(m);
            sum += s;
            for i in 0..4 {
                cnt[i] += n[i];
            }
        }
        diff_json.insert(name.into(), json!({"max": max, "mean": sum as f64 / (3 * w * h * 3) as f64, "per_ev": per_ev, "counts": counts(cnt)}));
    }

    let lic = |dep: &str, file: &str, l: &str| (dep.to_string(), json!({"licence": l, "file": file}));
    let reg = "~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f";
    let licences: serde_json::Map<String, Value> = [
        lic("wgpu", &format!("{reg}/wgpu-31.0.1/Cargo.toml (+ LICENSE.APACHE, LICENSE.MIT)"), "MIT OR Apache-2.0"),
        lic("rayon", &format!("{reg}/rayon-1.12.0/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT)"), "MIT OR Apache-2.0"),
        lic("pollster", &format!("{reg}/pollster-1.0.3/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT)"), "MIT OR Apache-2.0"),
        lic("bytemuck", &format!("{reg}/bytemuck-1.25.2/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT, LICENSE-ZLIB)"), "Zlib OR Apache-2.0 OR MIT"),
        lic("serde_json", &format!("{reg}/serde_json-1.0.154/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT)"), "MIT OR Apache-2.0"),
    ]
    .into_iter()
    .collect();

    let out = json!({
        "steps": 100, "width": w, "height": h, "input": input,
        "threads": rayon::current_num_threads(),
        "wgpu_version": "31.0.1",
        "adapter": info.name, "backend": format!("{:?}", info.backend),
        "gpu_setup_ms": gpu_setup_ms,
        "cpu": cpu, "gpu_render": gpu_render, "gpu_render_readback": gpu_render_readback,
        "gpu_render_rgba32float": gpu_render_rgba32float,
        "diff_8bit": diff_json, "licences": licences, "notes": notes,
    });
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/out/k1.json");
    std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/out")).unwrap();
    std::fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
