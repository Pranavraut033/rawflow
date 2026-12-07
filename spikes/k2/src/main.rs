// SPDX-License-Identifier: GPL-3.0-or-later
//! K2: (surface) wgpu surface on a Tauri window + 100 presented frames; (buffer) frame transports to a <canvas>.
//! Usage: rawflow-k2 surface | surface-hold | buffer. Merges results into spikes/out/k2.json and exits.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::Manager;

const W: usize = 1600;
const H: usize = 1067;
const OUT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../out/k2.json");
static PINGS: AtomicU64 = AtomicU64::new(0);

// ---------- results file ----------

fn merge(updates: Value, notes: &[String]) {
    let mut d: Value = std::fs::read_to_string(OUT).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    for (k, v) in updates.as_object().unwrap() {
        d[k] = v.clone();
    }
    let reg = "~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f";
    let lic = |file: String, l: &str| json!({"licence": l, "file": file});
    d["tauri_version"] = json!("2.13.0");
    d["wry_version"] = json!("0.58.2");
    d["wgpu_version"] = json!("31.0.1");
    d["licences"] = json!({
        "tauri": lic(format!("{reg}/tauri-2.13.0/Cargo.toml (+ LICENSE-APACHE-2.0, LICENSE-MIT)"), "Apache-2.0 OR MIT"),
        "tauri-build": lic(format!("{reg}/tauri-build-2.8.0/Cargo.toml (+ LICENSE-APACHE-2.0, LICENSE-MIT)"), "Apache-2.0 OR MIT"),
        "wgpu": lic(format!("{reg}/wgpu-31.0.1/Cargo.toml (+ LICENSE.APACHE, LICENSE.MIT)"), "MIT OR Apache-2.0"),
        "pollster": lic(format!("{reg}/pollster-1.0.3/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT)"), "MIT OR Apache-2.0"),
        "serde_json": lic(format!("{reg}/serde_json-1.0.157/Cargo.toml (+ LICENSE-APACHE, LICENSE-MIT)"), "MIT OR Apache-2.0"),
    });
    let mut all: Vec<Value> = d["notes"].as_array().cloned().unwrap_or_default();
    for n in notes {
        if !all.iter().any(|x| x == n) {
            all.push(json!(n));
        }
    }
    d["notes"] = json!(all);
    std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/../out")).unwrap();
    std::fs::write(OUT, serde_json::to_string_pretty(&d).unwrap()).unwrap();
}

fn stats(mut v: Vec<f64>) -> (f64, f64, f64, f64) {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    // p95 = 95th value of the sorted list (index 94 for 100 values); median = mean of the two middle values
    (v[0], (v[(n - 1) / 2] + v[n / 2]) / 2.0, v[(n as f64 * 0.95).ceil() as usize - 1], v[n - 1])
}

// ---------- commands ----------

static BASE: OnceLock<Vec<u8>> = OnceLock::new();

/// Deterministic 1600x1067 RGBA8 frame; a white bar moves with `i` so every frame differs.
fn frame(i: u32) -> Vec<u8> {
    let mut v = BASE
        .get_or_init(|| {
            let mut b = Vec::with_capacity(W * H * 4);
            for y in 0..H {
                for x in 0..W {
                    b.extend([(x * 255 / W) as u8, (y * 255 / H) as u8, 128, 255]);
                }
            }
            b
        })
        .clone();
    let x0 = (i as usize * 16) % (W - 16);
    for y in 0..64 {
        v[(y * W + x0) * 4..(y * W + x0 + 16) * 4].fill(255);
    }
    v
}

#[tauri::command]
fn get_mode() -> String {
    std::env::args().nth(1).unwrap_or_default()
}

#[tauri::command]
fn ping() {
    PINGS.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
fn frame_raw(i: u32) -> tauri::ipc::Response {
    tauri::ipc::Response::new(frame(i))
}

#[tauri::command]
fn report(results: Value) {
    merge(json!({"buffer": results}), &["buffer: frames come from Rust as a cloned base pattern + moving bar per call (clone cost is inside fetch_ms)".into()]);
    std::process::exit(0);
}

// ---------- surface ----------

const BLIT: &str = r#"
@group(0) @binding(0) var<uniform> size: vec4<f32>;
@group(0) @binding(1) var src: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let d = vec2<f32>(textureDimensions(src));
    let q = clamp(vec2<i32>(pos.xy / size.xy * d), vec2<i32>(0, 0), vec2<i32>(d) - vec2<i32>(1, 1));
    return textureLoad(src, q, 0);
}
"#;

fn run_surface(instance: wgpu::Instance, surface: wgpu::Surface<'static>, window: tauri::WebviewWindow) -> Result<Value, String> {
    // wait for the page to be alive (first ping) so presents happen with a running webview
    let t = Instant::now();
    while PINGS.load(Ordering::SeqCst) == 0 && t.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() }))
        .map_err(|e| e.to_string())?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let config = surface.get_default_config(&adapter, size.width, size.height).ok_or("no default surface config")?;
    surface.configure(&device, &config);

    let src = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: W as u32, height: H as u32, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let pix: Vec<u8> = (0..H).flat_map(|y| (0..W).flat_map(move |x| [(x * 255 / W) as u8, (y * 255 / H) as u8, (((x / 32 + y / 32) % 2) * 255) as u8, 255])).collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &src, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &pix,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W as u32 * 4), rows_per_image: Some(H as u32) },
        wgpu::Extent3d { width: W as u32, height: H as u32, depth_or_array_layers: 1 },
    );
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let dims: Vec<u8> = [size.width as f32, size.height as f32, 0.0, 0.0].iter().flat_map(|f| f.to_ne_bytes()).collect();
    queue.write_buffer(&ubuf, 0, &dims);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(BLIT.into()) });
    let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(config.format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sv = src.create_view(&Default::default());
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sv) },
        ],
    });

    let mut times = vec![];
    for _ in 0..100 {
        let t = Instant::now();
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            other => return Err(format!("get_current_texture: {other:?}")),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&pipe);
            rp.set_bind_group(0, &bg, &[]);
            rp.draw(0..3, 0..1);
        }
        queue.submit([enc.finish()]);
        queue.present(frame);
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let d2 = done.clone();
        queue.on_submitted_work_done(move || d2.store(true, Ordering::SeqCst));
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        assert!(done.load(Ordering::SeqCst));
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let (mn, med, p95, mx) = stats(times);

    // is the page still answering invoke after the frames? (it pings every 200 ms)
    let before = PINGS.load(Ordering::SeqCst);
    let t = Instant::now();
    while PINGS.load(Ordering::SeqCst) == before && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(json!({
        "frames": 100,
        "present_min_ms": mn, "present_median_ms": med, "present_p95_ms": p95, "present_max_ms": mx,
        "present_mode": format!("{:?}", config.present_mode),
        "surface_format": format!("{:?}", config.format),
        "surface_size": [size.width, size.height],
        "webview_alive_after": PINGS.load(Ordering::SeqCst) > before,
    }))
}

const TRANSPARENT_CFG: &str = "tauri.conf.json: app.macOSPrivateApi=true, app.windows[0].transparent=true; Cargo feature tauri/macos-private-api; \
page CSS: html,body{background:transparent}, canvas absent in surface mode; wgpu surface config alpha_mode left at get_default_config (Auto). \
No code flags beyond these. Tauri built the app and created the window without error.";

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let hold = mode == "surface-hold";
    if !matches!(mode.as_str(), "surface" | "surface-hold" | "buffer") {
        eprintln!("usage: rawflow-k2 surface|surface-hold|buffer");
        std::process::exit(2);
    }
    if !hold {
        let key = if mode == "buffer" { "buffer" } else { "surface" };
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(60));
            merge(json!({ key: {"error": "timeout"} }), &[]);
            std::process::exit(1);
        });
    }
    tauri::Builder::default()
        .register_uri_scheme_protocol("frame", |_ctx, req| {
            let n = req.uri().path().trim_start_matches('/').parse().unwrap_or(0);
            tauri::http::Response::builder()
                .header("Access-Control-Allow-Origin", "*")
                .header("Content-Type", "application/octet-stream")
                .body(frame(n))
                .unwrap()
        })
        .invoke_handler(tauri::generate_handler![get_mode, ping, frame_raw, report])
        .setup(move |app| {
            if mode == "buffer" {
                return Ok(());
            }
            let window = app.get_webview_window("main").expect("main window");
            // wgpu requires surface creation on the main thread on macOS; setup runs there.
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let finish = move |r: Result<Value, String>, created: bool| {
                let mut s = match r {
                    Ok(v) => v,
                    Err(e) => json!({"error": e}),
                };
                s["created"] = json!(created);
                for k in ["error", "frames", "present_min_ms", "present_median_ms", "present_p95_ms", "present_max_ms", "present_mode", "webview_alive_after"] {
                    if s.get(k).is_none() {
                        s[k] = Value::Null;
                    }
                }
                s["transparent_webview_config"] = json!(TRANSPARENT_CFG);
                merge(json!({"surface": s}), &["surface: visibility of the wgpu surface under the transparent webview is NOT judged here; owner looks via `surface-hold`".into()]);
            };
            match instance.create_surface(window.clone()) {
                Ok(surface) => {
                    std::thread::spawn(move || {
                        let r = run_surface(instance, surface, window);
                        finish(r, true);
                        if !hold {
                            std::process::exit(0);
                        }
                    });
                }
                Err(e) => {
                    finish(Err(e.to_string()), false);
                    if !hold {
                        std::process::exit(0);
                    }
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
