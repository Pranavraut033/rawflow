// SPDX-License-Identifier: GPL-3.0-or-later
// Preview passes (S03 §2.12): S02 stages 2–4 with the formulas, order and skip rules of
// render.rs `develop_region`. fs_scene: stages 2–3 per pixel. fs_blur_h / fs_blur_v: the
// clarity box blur of luma. fs_display: stage 4 per pixel, written as rgba8unorm.

struct U {
    a: vec4<f32>,      // gain, subject EV, mono, hsl on
    wb: vec4<f32>,     // white-balance gains
    tone: vec4<f32>,   // shadows, highlights, blacks, whites
    sv: vec4<f32>,     // saturation, vibrance, sigmoid c, sigmoid k
    hsl: array<vec4<f32>, 8>,
    disp: vec4<f32>,   // clarity k, LUT strength, fade, vignette
    sh: vec4<f32>,     // split-tone shadow tint, balance
    hi: vec4<f32>,     // split-tone highlight tint, split on
    geo: vec4<f32>,    // origin x, origin y, full w, full h
    grain: vec4<f32>,  // amount
    dims: vec4<i32>,   // rectangle w, h, clarity radius (0 = off), LUT size
    seed: vec4<u32>,   // seed low, seed high, has mask
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var lut: texture_3d<f32>;
@group(0) @binding(4) var cells_x: texture_2d<u32>;
@group(0) @binding(5) var cells_y: texture_2d<u32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn ld(t: texture_2d<f32>, p: vec2<i32>) -> vec4<f32> {
    let q = clamp(p, vec2<i32>(0, 0), vec2<i32>(u.dims.x - 1, u.dims.y - 1));
    return textureLoad(t, q, 0);
}
fn luma(c: vec3<f32>) -> f32 { return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b; }
fn max3(v: vec3<f32>) -> f32 { return max(v.r, max(v.g, v.b)); }
fn min3(v: vec3<f32>) -> f32 { return min(v.r, min(v.g, v.b)); }
fn rem_euclid(a: f32, b: f32) -> f32 {
    let r = a - b * trunc(a / b);
    return select(r, r + b, r < 0.0);
}

// ---------- stage 2: scene-linear ----------

fn desaturate(p: vec3<f32>) -> vec3<f32> {
    let m = max3(p);
    var t = clamp((m - 0.75) / 0.25, 0.0, 1.0);
    if (t == 0.0) { return p; }
    t = t * t * (3.0 - 2.0 * t);
    let l = max(luma(p), m * 0.9);
    return p + (l - p) * t;
}

fn mask_at(x: i32, y: i32) -> f32 { return textureLoad(t1, vec2<i32>(x, y), 0).r; }
fn mask_sample(uu: f32, vv: f32) -> f32 {
    let side = i32(textureDimensions(t1).x);
    let n = f32(side) - 1.0;
    let x = clamp(uu * n, 0.0, n);
    let y = clamp(vv * n, 0.0, n);
    let x0 = i32(floor(x));
    let y0 = i32(floor(y));
    let x1 = min(x0 + 1, side - 1);
    let y1 = min(y0 + 1, side - 1);
    let fx = x - f32(x0);
    let fy = y - f32(y0);
    return (mask_at(x0, y0) * (1.0 - fx) + mask_at(x1, y0) * fx) * (1.0 - fy)
        + (mask_at(x0, y1) * (1.0 - fx) + mask_at(x1, y1) * fx) * fy;
}

fn bump(z: f32, c: f32, s: f32) -> f32 {
    let d = (z - c) / s;
    return exp(-(d * d));
}
fn tone_regions(v: vec3<f32>) -> vec3<f32> {
    let z = log2(max(luma(v), 1e-6) / 0.18);
    let ev = (u.tone.x * bump(z, -2.0, 1.5) + u.tone.y * bump(z, 1.5, 1.2)) * 0.015
        + (u.tone.z * bump(z, -4.5, 1.5) + u.tone.w * bump(z, 2.8, 1.0)) * 0.01;
    return v * exp2(ev);
}

fn sat_vibrance(v: vec3<f32>) -> vec3<f32> {
    let l = luma(v);
    let mx = max3(v);
    var cur = 0.0;
    if (mx > 1e-6) { cur = (mx - min3(v)) / mx; }
    let f = (1.0 + u.sv.x / 100.0) * (1.0 + u.sv.y / 100.0 * (1.0 - cur));
    return max(l + (v - l) * f, vec3<f32>(0.0));
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> vec3<f32> {
    let c = v * s;
    let x = c * (1.0 - abs(rem_euclid(h / 60.0, 2.0) - 1.0));
    let m = v - c;
    var r = vec3<f32>(c, 0.0, x);
    switch (u32(h / 60.0)) {
        case 0u: { r = vec3<f32>(c, x, 0.0); }
        case 1u: { r = vec3<f32>(x, c, 0.0); }
        case 2u: { r = vec3<f32>(0.0, c, x); }
        case 3u: { r = vec3<f32>(0.0, x, c); }
        case 4u: { r = vec3<f32>(x, 0.0, c); }
        default: {}
    }
    return r + m;
}

fn hsl(v: vec3<f32>) -> vec3<f32> {
    let mx = max3(v);
    let mn = min3(v);
    if (mx <= 1e-6 || mx - mn <= 1e-6 * mx) { return v; }
    let d = mx - mn;
    var hue: f32;
    if (mx == v.r) {
        hue = 60.0 * rem_euclid((v.g - v.b) / d, 6.0);
    } else if (mx == v.g) {
        hue = 60.0 * ((v.b - v.r) / d + 2.0);
    } else {
        hue = 60.0 * ((v.r - v.g) / d + 4.0);
    }
    var s = d / mx;
    var val = mx;
    var centres = array<f32, 8>(0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0);
    var i = 7;
    for (var k = 7; k >= 0; k--) {
        if (centres[k] <= hue) { i = k; break; }
    }
    let c0 = centres[i];
    var c1 = 360.0;
    if (i < 7) { c1 = centres[i + 1]; }
    let t = (hue - c0) / (c1 - c0);
    let j = (i + 1) % 8;
    let m = u.hsl[i].xyz * (1.0 - t) + u.hsl[j].xyz * t;
    hue = rem_euclid(hue + m.x / 100.0 * 30.0, 360.0);
    let sat0 = s;
    s = clamp(s * (1.0 + m.y / 100.0), 0.0, 1.0);
    val = val * exp2(m.z / 100.0 * sat0);
    return hsv_to_rgb(hue, s, val);
}

// ---------- stage 3: tone map ----------

fn sig(x: f32) -> f32 {
    let xc = select(pow(x, u.sv.z), 0.0, x <= 0.0);
    return xc / (xc + u.sv.w);
}
fn sigmoid_rgb(v: vec3<f32>) -> vec3<f32> {
    let n = max3(v);
    if (n <= 1e-9) { return vec3<f32>(0.0); }
    let r = sig(n) / n;
    return 0.6 * v * r + 0.4 * vec3<f32>(sig(v.r), sig(v.g), sig(v.b));
}
fn enc(c: f32) -> f32 {
    if (c <= 0.0031308) { return 12.92 * c; }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

@fragment fn fs_scene(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var v = desaturate(max(ld(t0, p).rgb, vec3<f32>(0.0)));
    var lift = 0.0;
    if (u.seed.z != 0u) {
        lift = u.a.y * mask_sample((u.geo.x + f32(p.x)) / u.geo.z, (u.geo.y + f32(p.y)) / u.geo.w);
    }
    let g = u.a.x * exp2(lift);
    v = v * g * u.wb.rgb;
    if (lift > 0.0) {
        let l = luma(v);
        v = max(l + (v - l) * (1.0 + 0.15 * lift), vec3<f32>(0.0));
    }
    if (any(u.tone != vec4<f32>(0.0))) { v = tone_regions(v); }
    if (u.sv.x != 0.0 || u.sv.y != 0.0) { v = sat_vibrance(v); }
    if (u.a.w != 0.0) { v = hsl(v); }
    if (u.a.z > 0.0) {
        let m = 0.35 * v.r + 0.5 * v.g + 0.15 * v.b;
        v = v + (m - v) * u.a.z;
    }
    let s = sigmoid_rgb(v);
    return vec4<f32>(enc(s.r), enc(s.g), enc(s.b), 1.0);
}

// ---------- stage 4: display-encoded ----------

@fragment fn fs_blur_h(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let r = u.dims.z;
    var s = 0.0;
    for (var o = -r; o <= r; o++) { s += luma(ld(t0, p + vec2<i32>(o, 0)).rgb); }
    return vec4<f32>(s / f32(2 * r + 1), 0.0, 0.0, 1.0);
}

@fragment fn fs_blur_v(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let r = u.dims.z;
    var s = 0.0;
    for (var o = -r; o <= r; o++) { s += ld(t0, p + vec2<i32>(0, o)).r; }
    return vec4<f32>(s / f32(2 * r + 1), 0.0, 0.0, 1.0);
}

fn lat(r: i32, g: i32, b: i32) -> vec3<f32> { return textureLoad(lut, vec3<i32>(r, g, b), 0).rgb; }
// Tetrahedral, the arithmetic of `Lut::apply` (lut.rs).
fn lut_apply(c: vec3<f32>) -> vec3<f32> {
    let size = u.dims.w;
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(size - 1);
    let i = min(vec3<i32>(floor(x)), vec3<i32>(size - 2));
    let f = x - vec3<f32>(i);
    let r = i.x;
    let g = i.y;
    let b = i.z;
    let fr = f.x;
    let fg = f.y;
    let fb = f.z;
    let c000 = lat(r, g, b);
    let c111 = lat(r + 1, g + 1, b + 1);
    if (fr > fg) {
        if (fg > fb) {
            return (1.0 - fr) * c000 + (fr - fg) * lat(r + 1, g, b) + (fg - fb) * lat(r + 1, g + 1, b) + fb * c111;
        } else if (fr > fb) {
            return (1.0 - fr) * c000 + (fr - fb) * lat(r + 1, g, b) + (fb - fg) * lat(r + 1, g, b + 1) + fg * c111;
        }
        return (1.0 - fb) * c000 + (fb - fr) * lat(r, g, b + 1) + (fr - fg) * lat(r + 1, g, b + 1) + fg * c111;
    } else if (fb > fg) {
        return (1.0 - fb) * c000 + (fb - fg) * lat(r, g, b + 1) + (fg - fr) * lat(r, g + 1, b + 1) + fr * c111;
    } else if (fb > fr) {
        return (1.0 - fg) * c000 + (fg - fb) * lat(r, g + 1, b) + (fb - fr) * lat(r, g + 1, b + 1) + fr * c111;
    }
    return (1.0 - fg) * c000 + (fg - fr) * lat(r, g + 1, b) + (fr - fb) * lat(r + 1, g + 1, b) + fb * c111;
}

// splitmix64-style noise of render.rs `noise`, u64 maths on (low, high) u32 pairs.
fn mul32(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let mid = (p00 >> 16u) + (p01 & 0xffffu) + (p10 & 0xffffu);
    return vec2<u32>((p00 & 0xffffu) | (mid << 16u), a1 * b1 + (p01 >> 16u) + (p10 >> 16u) + (mid >> 16u));
}
fn mul64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let p = mul32(a.x, b.x);
    return vec2<u32>(p.x, p.y + a.x * b.y + a.y * b.x);
}
fn xor_shr(z: vec2<u32>, s: u32) -> vec2<u32> {
    return z ^ vec2<u32>((z.x >> s) | (z.y << (32u - s)), z.y >> s);
}
fn noise(x: u32, y: u32) -> f32 {
    var z = u.seed.xy ^ mul64(vec2<u32>(y, x), vec2<u32>(0x7F4A7C15u, 0x9E3779B9u));
    z = mul64(xor_shr(z, 30u), vec2<u32>(0x1CE4E5B9u, 0xBF58476Du));
    z = mul64(xor_shr(z, 27u), vec2<u32>(0x133111EBu, 0x94D049BBu));
    z = xor_shr(z, 31u);
    return f32(z.y >> 8u) / 8388608.0 - 1.0;
}

@fragment fn fs_display(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var v = ld(t0, p).rgb;
    if (u.dims.z > 0) {
        let l = luma(v);
        let b = ld(t1, p).r;
        let lc = clamp(l, 0.0, 1.0);
        v = v + (l - b) * u.disp.x * 4.0 * lc * (1.0 - lc);
    }
    if (u.disp.y > 0.0) {
        let t = lut_apply(clamp(v, vec3<f32>(0.0), vec3<f32>(1.0)));
        v = v + (t - v) * u.disp.y;
    }
    if (u.hi.w != 0.0) {
        let l = clamp(luma(v), 0.0, 1.0);
        let ws = (1.0 - l) * (1.0 - l) * clamp(1.0 - u.sh.w, 0.0, 2.0);
        let wh = l * l * clamp(1.0 + u.sh.w, 0.0, 2.0);
        v = v + u.sh.rgb * ws + u.hi.rgb * wh;
    }
    if (u.disp.z > 0.0) { v = u.disp.z + v * (1.0 - u.disp.z); }
    if (u.disp.w != 0.0) {
        let cx = u.geo.z / 2.0;
        let cy = u.geo.w / 2.0;
        let dx = u.geo.x + f32(p.x) - cx;
        let dy = u.geo.y + f32(p.y) - cy;
        let r2 = (dx * dx + dy * dy) / (cx * cx + cy * cy);
        v = v * max(1.0 + u.disp.w / 100.0 * 0.6 * r2 * sqrt(r2), 0.0);
    }
    if (u.grain.x > 0.0) {
        let cx = textureLoad(cells_x, vec2<i32>(p.x, 0), 0).r;
        let cy = textureLoad(cells_y, vec2<i32>(p.y, 0), 0).r;
        let l = clamp(luma(v), 0.0, 1.0);
        v = v + noise(cx, cy) * (u.grain.x / 100.0 * 0.08 * 4.0 * l * (1.0 - l));
    }
    return vec4<f32>(v, 1.0);
}
