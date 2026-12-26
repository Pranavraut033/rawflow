// SPDX-License-Identifier: GPL-3.0-or-later
// Preview passes (S03 §2.12): S02 stages 2–5 with the formulas, order and skip rules of
// render.rs `develop_region`. fs_nr_in, fs_nr_level: the `nr` wavelet levels (rgba32float,
// LEVEL an override constant). fs_scene: stages 2–3 per pixel (the `nr` inverse, `wb_preset`, dehaze, curve included). fs_blur_h /
// fs_blur_v: the clarity box blur of luma. fs_display: stage 4 per pixel; fs_style, fs_sh_h,
// fs_sh_v, fs_final: the same with sharpen between the vignette and the grain. fs_geo: stage 5,
// one Catmull-Rom resample of the float frame through a map of source positions built from
// `geometry::Mapper` (the same maths as the CPU), written as rgba8unorm.

struct U {
    a: vec4<f32>,      // gain, subject EV, mono, hsl on
    wb: vec4<f32>,     // white-balance gains
    tone: vec4<f32>,   // shadows, highlights, blacks, whites
    sv: vec4<f32>,     // saturation, vibrance, sigmoid c, sigmoid k
    hsl: array<vec4<f32>, 8>,
    disp: vec4<f32>,   // clarity k, LUT strength, fade, vignette
    sh: vec4<f32>,     // split-tone shadow tint, balance
    hi: vec4<f32>,     // split-tone highlight tint, split on
    mi: vec4<f32>,     // split-tone midtone tint, midtones on
    geo: vec4<f32>,    // origin x, origin y, full w, full h
    grain: vec4<f32>,  // amount
    dims: vec4<i32>,   // rectangle w, h, clarity radius (0 = off), LUT size
    seed: vec4<u32>,   // seed low, seed high, has mask, probe mode
    nrv: vec4<f32>,    // nr: variance added back to R, G, B; on
    nrt: array<vec4<f32>, 5>, // nr per level: thresholds of Y, C1, C2; hole step
    ex: vec4<f32>,     // sharpen amount, masking threshold, half-width k, highlight fade on
    kern: array<vec4<f32>, 5>, // sharpen taps, 2k+1 of them
    cm: vec4<u32>,     // curve mask: bit set*4 + (luma, r, g, b)
    hz: vec4<f32>,     // dehaze: airlight R, G, B; strength (0 = off)
    cam: array<vec4<f32>, 3>, // wb_preset: linear sRGB to camera RGB; coefficient
    rgb: array<vec4<f32>, 3>, // wb_preset: balanced camera RGB to linear sRGB; where a blown one stops (0 = off)
    tn: array<vec4<f32>, 12>, // tone sliders: minus the slope of one unit at 12 brightnesses
    lw: vec4<f32>,     // masks: white balance at temp and tint 0; how many masks
    own: vec4<f32>,    // the photo's temp, tint, contrast, saturation
    loc: array<Mask, 8>,
};
// What a mask adds where its weight is 1.
struct Mask {
    tone: vec4<f32>,   // as U.tone
    more: vec4<f32>,   // as U.own
    ev: vec4<f32>,     // exposure, its layer in `grids`
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var lut: texture_3d<f32>;
@group(0) @binding(4) var cells_x: texture_2d<u32>;
@group(0) @binding(5) var cells_y: texture_2d<u32>;
@group(0) @binding(6) var curves: texture_2d<f32>;
@group(0) @binding(7) var t2: texture_2d<f32>;
@group(0) @binding(8) var haze: texture_2d<f32>;
@group(0) @binding(9) var grids: texture_2d_array<f32>;

override LEVEL: u32 = 0u;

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

// ---------- detail.dehaze: render.rs `HazeMap::remove` ----------

fn haze_ab(uu: f32, vv: f32) -> vec2<f32> {
    let dim = vec2<i32>(textureDimensions(haze));
    let n = vec2<f32>(dim) - 1.0;
    let x = clamp(uu * f32(dim.x) - 0.5, 0.0, n.x);
    let y = clamp(vv * f32(dim.y) - 0.5, 0.0, n.y);
    let x0 = i32(floor(x));
    let y0 = i32(floor(y));
    let x1 = min(x0 + 1, dim.x - 1);
    let y1 = min(y0 + 1, dim.y - 1);
    let fx = x - f32(x0);
    let fy = y - f32(y0);
    let top = mix(textureLoad(haze, vec2<i32>(x0, y0), 0).rg, textureLoad(haze, vec2<i32>(x1, y0), 0).rg, fx);
    let bot = mix(textureLoad(haze, vec2<i32>(x0, y1), 0).rg, textureLoad(haze, vec2<i32>(x1, y1), 0).rg, fx);
    return mix(top, bot, fy);
}

fn dehaze(v: vec3<f32>, p: vec2<i32>) -> vec3<f32> {
    let ab = haze_ab((u.geo.x + f32(p.x) + 0.5) / u.geo.z, (u.geo.y + f32(p.y) + 0.5) / u.geo.w);
    let d = clamp(ab.x * luma(v) / luma(u.hz.rgb) + ab.y, 0.0, 1.0);
    let t = max(1.0 - 0.95 * u.hz.w * d, 0.3);
    return max((v - u.hz.rgb * (1.0 - t)) / t, vec3<f32>(0.0));
}

// ---------- wb_preset: render.rs `CamWb`, `rebuild_highlights`, `cam_to_srgb` ----------

fn to_cam(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(u.cam[0].xyz, v), dot(u.cam[1].xyz, v), dot(u.cam[2].xyz, v));
}
// What channels `a` and `b`, clipped by `ta` and `tb`, say of the third.
fn cam_est(a: f32, ta: f32, b: f32, tb: f32) -> f32 {
    return max(max(sqrt(max(a * b, 0.0)), tb * a), ta * b);
}
fn cam_wb(v: vec3<f32>) -> vec3<f32> {
    let seen = to_cam(v);
    let s = clamp((seen - 0.90) / 0.08, vec3<f32>(0.0), vec3<f32>(1.0));
    let t = s * s * (3.0 - 2.0 * s);
    let top = vec3<f32>(u.rgb[0].w, u.rgb[1].w, u.rgb[2].w);
    let c = seen * top / max(seen, top) * vec3<f32>(u.cam[0].w, u.cam[1].w, u.cam[2].w);
    let er = cam_est(c.g, t.g, c.b, t.b);
    let eg = cam_est(c.r, t.r, c.b, t.b);
    let eb = cam_est(c.r, t.r, c.g, t.g);
    let mr = min(er, c.g);
    let mb = min(eb, c.g);
    let e = vec3<f32>(mr + t.g * (er - mr), eg, mb + t.g * (eb - mb));
    let q = c + t * max(e - c, vec3<f32>(0.0));
    var o = vec3<f32>(dot(u.rgb[0].xyz, q), dot(u.rgb[1].xyz, q), dot(u.rgb[2].xyz, q));
    if (t.g > 0.0) { o.g = max(o.g, t.g * min(o.r, o.b)); }
    return max(o, vec3<f32>(0.0));
}

fn bump(z: f32, c: f32, s: f32) -> f32 {
    let d = (z - c) / s;
    return exp(-(d * d));
}
fn tone_ease(r: f32) -> f32 {
    if (r <= 0.91) { return 1.0; }
    return (0.91 + 0.09 * (1.0 - exp(-(r - 0.91) / 0.09))) / r;
}
// The totals (shadows, highlights, blacks, whites) of one pixel, scaled so that tones never invert (render.rs).
fn tone_limits(t: vec4<f32>) -> vec4<f32> {
    var r = 0.0;
    for (var k = 0; k < 12; k++) {
        let f = max(t * u.tn[k], vec4<f32>(0.0));
        r = max(r, (f.x + f.z) / 0.88);
    }
    let low = tone_ease(r);
    r = 0.0;
    for (var k = 0; k < 12; k++) {
        let f = max(t * u.tn[k], vec4<f32>(0.0));
        r = max(r, (f.y + f.w) / (0.95 - low * (f.x + f.z)));
    }
    let high = tone_ease(r);
    return t * vec4<f32>(low, high, low, high);
}
fn tone_regions(v: vec3<f32>, t: vec4<f32>) -> vec3<f32> {
    let z = log2(max(luma(v), 1e-6) / 0.18);
    let ev = (t.x * bump(z, -2.0, 1.5) + t.y * bump(z, 1.5, 1.2)) * 0.015
        + (t.z * bump(z, -4.5, 1.5) + t.w * bump(z, 2.8, 1.0)) * 0.01;
    return v * exp2(ev);
}

// ---------- masks: local.rs `totals`, render.rs `with_local`, `contrast_power`, `wb_gains` ----------

struct Totals { tone: vec4<f32>, more: vec4<f32>, ev: f32, on: bool };

fn mask_totals(p: vec2<i32>) -> Totals {
    var t = Totals(vec4<f32>(0.0), vec4<f32>(0.0), 0.0, false);
    let dim = vec2<f32>(textureDimensions(grids));
    let x = clamp((u.geo.xy + vec2<f32>(p) + 0.5) / u.geo.zw * dim - 0.5, vec2<f32>(0.0), dim - 1.0);
    let a = vec2<i32>(x);
    let b = min(a + 1, vec2<i32>(dim) - 1);
    let f = x - vec2<f32>(a);
    for (var k = 0; k < i32(u.lw.w); k++) {
        let l = i32(u.loc[k].ev.y);
        let top = mix(textureLoad(grids, a, l, 0).r, textureLoad(grids, vec2<i32>(b.x, a.y), l, 0).r, f.x);
        let bot = mix(textureLoad(grids, vec2<i32>(a.x, b.y), l, 0).r, textureLoad(grids, b, l, 0).r, f.x);
        let w = mix(top, bot, f.y);
        if (w > 0.0) {
            t.tone += w * u.loc[k].tone;
            t.more += w * u.loc[k].more;
            t.ev += w * u.loc[k].ev.x;
            t.on = true;
        }
    }
    return t;
}
fn with_local(own: vec4<f32>, add: vec4<f32>) -> vec4<f32> {
    return clamp(own + add, min(own, vec4<f32>(-100.0)), max(own, vec4<f32>(100.0)));
}
fn wb_at(temp: f32, tint: f32) -> vec3<f32> {
    let g = exp2(vec3<f32>(temp * 0.35, -tint * 0.25, -temp * 0.35) / 100.0);
    return u.lw.rgb * g / luma(g);
}
fn sig_slope(c: f32) -> f32 { return max(1.0 + c / 200.0, 0.05); }

fn sat_vibrance(v: vec3<f32>, sat: f32) -> vec3<f32> {
    let l = luma(v);
    let mx = max3(v);
    var cur = 0.0;
    if (mx > 1e-6) { cur = (mx - min3(v)) / mx; }
    let f = (1.0 + sat / 100.0) * (1.0 + u.sv.y / 100.0 * (1.0 - cur));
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

// The clamped, desaturated pixel `nr` and the gain step read (render.rs `clamp_desat`); signed until `wb_preset` ran.
fn src_px(p: vec2<i32>) -> vec3<f32> {
    if (u.rgb[0].w != 0.0) { return ld(t0, p).rgb; }
    let v = max(ld(t0, p).rgb, vec3<f32>(0.0));
    if (u.ex.w != 0.0) { return desaturate(v); }
    return v;
}

// ---------- detail.nr: render.rs `nr_denoise` ----------

const B3 = array<f32, 5>(1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0);

// √ of the clamped, desaturated pixel in the opponent planes Y, C1, C2 (render.rs `nr_opp`).
@fragment fn fs_nr_in(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let v = src_px(vec2<i32>(pos.xy));
    let q = sign(v) * sqrt(abs(v)); // `v` is not negative without a `wb_preset`
    return vec4<f32>((q.r + q.g + q.b) / 3.0, (q.r - q.b) / 2.0, (2.0 * q.g - q.r - q.b) / 4.0, 0.0);
}

struct NrOut {
    @location(0) c: vec4<f32>,
    @location(1) acc: vec4<f32>,
};

fn soft(d: vec3<f32>, t: vec3<f32>) -> vec3<f32> {
    return sign(d) * max(abs(d) - t, vec3<f32>(0.0));
}

// One à-trous level: t0 = the planes so far, t1 = the shrunk bands so far (unread at level 0).
// Rows then columns, in the CPU's order.
@fragment fn fs_nr_level(@builtin(position) pos: vec4<f32>) -> NrOut {
    let p = vec2<i32>(pos.xy);
    let lv = u.nrt[LEVEL];
    let st = i32(lv.w);
    var s = vec3<f32>(0.0);
    for (var j = 0; j < 5; j++) {
        var row = vec3<f32>(0.0);
        for (var i = 0; i < 5; i++) {
            row += B3[i] * ld(t0, p + vec2<i32>((i - 2) * st, (j - 2) * st)).rgb;
        }
        s += B3[j] * row;
    }
    let c = ld(t0, p).rgb;
    var acc = vec3<f32>(0.0);
    if (LEVEL != 0u) { acc = ld(t1, p).rgb; }
    acc += soft(c - s, lv.xyz);
    return NrOut(vec4<f32>(s, 0.0), vec4<f32>(acc, 0.0));
}

// The inverse: smooth planes (t0) plus shrunk bands (t2), back to RGB, squared, variance added.
fn nr_back(p: vec2<i32>) -> vec3<f32> {
    let o = ld(t0, p).rgb + textureLoad(t2, clamp(p, vec2<i32>(0, 0), vec2<i32>(u.dims.x - 1, u.dims.y - 1)), 0).rgb;
    let q = vec3<f32>(o.x + o.y - 2.0 * o.z / 3.0, o.x + 4.0 * o.z / 3.0, o.x - o.y - 2.0 * o.z / 3.0);
    if (u.rgb[0].w != 0.0) { return q * abs(q) + u.nrv.rgb; }
    let m = max(q, vec3<f32>(0.0));
    return m * m + u.nrv.rgb;
}

// ---------- curve (S02 §3.7): 1024-entry tables, row set*4 + (luma, r, g, b) ----------

fn cv(row: i32, x: f32) -> f32 {
    let s = clamp(x, 0.0, 1.0) * 1023.0;
    let i = i32(s);
    let a = textureLoad(curves, vec2<i32>(i, row), 0).r;
    let b = textureLoad(curves, vec2<i32>(min(i + 1, 1023), row), 0).r;
    return a + (b - a) * (s - f32(i));
}
fn curve_set(which: i32, v0: vec3<f32>) -> vec3<f32> {
    var v = v0;
    let base = which * 4;
    let m = u.cm.x >> u32(base);
    if ((m & 1u) != 0u) {
        let y = luma(v);
        let d = cv(base, y) - y;
        v = clamp(v + vec3<f32>(d), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if ((m & 2u) != 0u) { v.r = cv(base + 1, v.r); }
    if ((m & 4u) != 0u) { v.g = cv(base + 2, v.g); }
    if ((m & 8u) != 0u) { v.b = cv(base + 3, v.b); }
    return v;
}

@fragment fn fs_scene(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var v: vec3<f32>;
    if (u.nrv.w != 0.0) { v = nr_back(p); } else { v = src_px(p); }
    if (u.rgb[0].w != 0.0) { v = cam_wb(v); }
    if (u.hz.w > 0.0) { v = dehaze(v, p); }
    var lift = 0.0;
    if (u.seed.z != 0u) {
        lift = u.a.y * mask_sample((u.geo.x + f32(p.x)) / u.geo.z, (u.geo.y + f32(p.y)) / u.geo.w);
    }
    var g = u.a.x * exp2(lift);
    var wb = u.wb.rgb;
    var tone = u.tone;
    var sat = u.sv.x;
    var power = 1.0;
    if (u.lw.w > 0.0) {
        let t = mask_totals(p);
        if (t.on) {
            let own = with_local(u.own, t.more);
            g *= exp2(clamp(t.ev, -4.0, 4.0));
            wb = wb_at(own.x, own.y);
            tone = with_local(u.tone, t.tone);
            power = clamp(sig_slope(own.z) / sig_slope(u.own.z), 1.0 / 3.0, 3.0);
            sat = own.w;
        }
    }
    v = v * g * wb;
    if (lift > 0.0) {
        let l = luma(v);
        v = max(l + (v - l) * (1.0 + 0.15 * lift), vec3<f32>(0.0));
    }
    if (power != 1.0) { v = v * pow(max(luma(v), 1e-6) / 0.18, power - 1.0); }
    if (any(tone != vec4<f32>(0.0))) { v = tone_regions(v, tone_limits(tone)); }
    if (sat != 0.0 || u.sv.y != 0.0) { v = sat_vibrance(v, sat); }
    if (u.a.w != 0.0) { v = hsl(v); }
    if (u.a.z > 0.0) {
        let m = 0.35 * v.r + 0.5 * v.g + 0.15 * v.b;
        v = v + (m - v) * u.a.z;
    }
    let s = sigmoid_rgb(v);
    var e = vec3<f32>(enc(s.r), enc(s.g), enc(s.b));
    if (u.cm.x != 0u) {
        e = curve_set(0, e);
        e = curve_set(1, e);
    }
    return vec4<f32>(e, 1.0);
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
fn noise_with(seed: vec2<u32>, x: u32, y: u32) -> f32 {
    var z = seed ^ mul64(vec2<u32>(y, x), vec2<u32>(0x7F4A7C15u, 0x9E3779B9u));
    z = mul64(xor_shr(z, 30u), vec2<u32>(0x1CE4E5B9u, 0xBF58476Du));
    z = mul64(xor_shr(z, 27u), vec2<u32>(0x133111EBu, 0x94D049BBu));
    z = xor_shr(z, 31u);
    return f32(z.y >> 8u) / 8388608.0 - 1.0;
}
fn noise(x: u32, y: u32) -> f32 { return noise_with(u.seed.xy, x, y); }

// Grain at rectangle pixel `p`; the cell indices come from the CPU (S02 §3.11).
fn grain(p: vec2<i32>, v: vec3<f32>) -> vec3<f32> {
    if (u.grain.x > 0.0) {
        let cx = textureLoad(cells_x, vec2<i32>(p.x, 0), 0).r;
        let cy = textureLoad(cells_y, vec2<i32>(p.y, 0), 0).r;
        let l = clamp(luma(v), 0.0, 1.0);
        return v + noise(cx, cy) * (u.grain.x / 100.0 * 0.08 * 4.0 * l * (1.0 - l));
    }
    return v;
}

// Test probe (S02-A35): `seed.w` 1 = noise of the (seed low, seed high, x, y) texels of
// `cells_x`, 0 = the first component of each texel, both as raw u32 bits.
@fragment fn fs_probe(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let t = textureLoad(cells_x, vec2<i32>(pos.xy), 0);
    if (u.seed.w == 1u) {
        return vec4<u32>(bitcast<u32>(noise_with(t.xy, t.z, t.w)), 0u, 0u, 0u);
    }
    return vec4<u32>(t.x, 0u, 0u, 0u);
}

// Stage 4 up to the vignette (clarity, LUT, split tone, fade, vignette).
fn style(p: vec2<i32>) -> vec3<f32> {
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
        if (u.mi.w != 0.0) { v = v + u.mi.rgb * (2.0 * l * (1.0 - l)); }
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
    return v;
}

// Without sharpen: stage 4 whole, grain included.
@fragment fn fs_display(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    return vec4<f32>(grain(p, style(p)), 1.0);
}

// With sharpen: the styled frame, then the blur of its luma, then `fs_final`.
@fragment fn fs_style(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(style(vec2<i32>(pos.xy)), 1.0);
}

fn tap(i: i32) -> f32 { return u.kern[i / 4][i % 4]; }

@fragment fn fs_sh_h(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let k = i32(u.ex.z);
    var s = 0.0;
    for (var j = 0; j <= 2 * k; j++) { s += tap(j) * luma(ld(t0, p + vec2<i32>(j - k, 0)).rgb); }
    return vec4<f32>(s, 0.0, 0.0, 1.0);
}

@fragment fn fs_sh_v(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let k = i32(u.ex.z);
    var s = 0.0;
    for (var j = 0; j <= 2 * k; j++) { s += tap(j) * ld(t0, p + vec2<i32>(0, j - k)).r; }
    return vec4<f32>(s, 0.0, 0.0, 1.0);
}

fn smooth_step(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// t0 = the styled frame, t1 = the blurred luma: unsharp mask (S02 §3.8), then grain.
@fragment fn fs_final(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let v = ld(t0, p).rgb;
    let d = luma(v) - ld(t1, p).r;
    var m = 1.0;
    if (u.ex.y > 0.0) { m = smooth_step(u.ex.y, 2.0 * u.ex.y, abs(d)); }
    let add = 1.5 * u.ex.x * m * d;
    let s = clamp(v + vec3<f32>(add), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(grain(p, s), 1.0);
}

// ---------- stage 5: one Catmull-Rom resample (geometry.rs `bicubic`) ----------

fn catmull_rom(t: f32) -> vec4<f32> {
    return vec4<f32>(
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    );
}

// t0 = the float frame of the rectangle, t1 = source position of each output pixel in level
// coordinates (`geometry::Mapper`), `geo.xy` = the rectangle's origin.
@fragment fn fs_geo(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let raw = textureLoad(t1, p, 0).rg;
    // Off the turned picture (uncropped preview): alpha 0, see `OUTSIDE` in preview.rs.
    if (raw.x < -1.0e8) {
        return vec4<f32>(0.0);
    }
    let m = raw - u.geo.xy;
    let f0 = floor(m);
    let f = m - f0;
    let lim = vec2<f32>(f32(u.dims.x), f32(u.dims.y));
    // From -2 on, all four pixels of a row or column are the edge pixel, however far off the position is.
    let i0 = vec2<i32>(clamp(f0, vec2<f32>(-2.0), lim));
    let wx = catmull_rom(f.x);
    let wy = catmull_rom(f.y);
    var v = vec3<f32>(0.0);
    var lo = vec3<f32>(1.0e9);
    var hi = vec3<f32>(-1.0e9);
    for (var j = 0; j < 4; j++) {
        let a = ld(t0, i0 + vec2<i32>(-1, j - 1)).rgb;
        let b = ld(t0, i0 + vec2<i32>(0, j - 1)).rgb;
        let c = ld(t0, i0 + vec2<i32>(1, j - 1)).rgb;
        let d = ld(t0, i0 + vec2<i32>(2, j - 1)).rgb;
        v += (a * wx.x + b * wx.y + c * wx.z + d * wx.w) * wy[j];
        if (j == 1 || j == 2) {
            lo = min(lo, min(b, c));
            hi = max(hi, max(b, c));
        }
    }
    return vec4<f32>(clamp(v, lo, hi), 1.0);
}
