// SPDX-License-Identifier: GPL-3.0-or-later
//! P0 spike S4: LibRaw via rsraw 0.1.1, same files as the rawler spike.
//! Usage: libraw <dir-with-ARWs>
//! Every LibRaw param we need is reachable through `AsMut<libraw_data_t>`
//! even though rsraw only wraps a few setters.
use rsraw::{RawImage, BIT_DEPTH_16};
use std::time::Instant;

fn run(buf: &[u8], half: bool) -> (u128, u32, u32, f64, f64) {
    let t = Instant::now();
    let mut raw = RawImage::open(buf).unwrap();
    raw.unpack().unwrap();
    let p = &mut raw.as_mut().params;
    p.gamm[0] = 1.0; // linear output
    p.gamm[1] = 1.0;
    p.no_auto_bright = 1;
    p.output_color = 1; // sRGB primaries, linear
    p.highlight = 2; // blend
    p.use_camera_wb = 1;
    p.user_qual = 3; // AHD
    p.half_size = half as i32;
    let img = raw.process::<BIT_DEPTH_16>().unwrap();
    let ms = t.elapsed().as_millis();
    let px: &[u16] = &img;
    let clipped = px
        .chunks_exact(3)
        .filter(|c| c.iter().any(|&v| v >= 65500))
        .count() as f64
        / (px.len() / 3) as f64;
    let mut g: Vec<u16> = px.chunks_exact(3).map(|c| c[1]).collect();
    g.sort_unstable();
    (
        ms,
        img.width(),
        img.height(),
        clipped * 100.0,
        g[g.len() / 2] as f64 / 65535.0,
    )
}

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    files.sort();
    for f in files {
        let buf = std::fs::read(&f).unwrap();
        let t = Instant::now();
        let mut raw = RawImage::open(&buf).unwrap();
        let thumbs = raw.extract_thumbs().unwrap();
        let t_thumb = t.elapsed().as_millis();
        let tdims: Vec<_> = thumbs
            .iter()
            .map(|t| (t.width, t.height, t.data.len() / 1024))
            .collect();
        let full = run(&buf, false);
        let half = run(&buf, true);
        println!("{}: thumbs(w,h,KB)={tdims:?} {t_thumb}ms | full {}x{} {}ms clipped={:.4}% p50_g={:.4} | half {}x{} {}ms",
            f.file_stem().unwrap().to_string_lossy(), full.1, full.2, full.0, full.3, full.4, half.1, half.2, half.0);
    }
}
