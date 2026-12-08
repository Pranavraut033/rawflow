//! K6: tiled 4x upscale of a photo through `ort`, with time per tile and a saved crop.
//! Usage: k6 <model.onnx> <cpu|coreml> <tile> <overlap> <input.jpg> <out prefix> <full | nx,ny>
//! `full` runs the whole photo. `nx,ny` runs the same pipeline on a centred sub-rectangle of nx*ny tiles and
//! extrapolates to the whole photo (the band buffer is allocated at full width either way, so memory is comparable).
//! Tiles are `tile` px with `overlap` px shared with a neighbour; the output is blended with linear feathering over the
//! overlap and written row band by row band (no full 4x image is held; a 384 MP RGB8 buffer would add 1.15 GB).
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder, RgbImage};
use ort::{session::Session, value::Tensor};
use std::{io::Write, time::Instant};

const S: usize = 4;

fn grid(len: usize, tile: usize, step: usize) -> usize {
    (len - tile).div_ceil(step) + 1
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (model, ep, tile, ov, input, out, sub) = (&a[1], &a[2], a[3].parse::<usize>().unwrap(), a[4].parse::<usize>().unwrap(), &a[5], &a[6], &a[7]);
    let step = tile - ov;
    let t0 = Instant::now();
    let img: RgbImage = image::open(input).unwrap().to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    println!("input {input}: {w}x{h} = {:.1} MP, decode {:.0} ms", (w * h) as f64 / 1e6, t0.elapsed().as_secs_f64() * 1e3);
    let (nx_full, ny_full) = (grid(w, tile, step), grid(h, tile, step));
    let total_tiles = nx_full * ny_full;
    println!("tile {tile}, overlap {ov}, step {step}: full photo = {nx_full} x {ny_full} = {total_tiles} tiles");

    let t1 = Instant::now();
    let env: &'static _ = Box::leak(Box::new(ort::init().with_name("k6").build().unwrap()));
    let mut b = Session::builder(env).unwrap();
    if ep == "coreml" {
        #[cfg(feature = "coreml")]
        {
            b = b.with_execution_providers([ort::ep::CoreML::default().build()]).unwrap();
        }
        #[cfg(not(feature = "coreml"))]
        panic!("built without the `coreml` feature");
    }
    let mut session = b.commit_from_file(model).unwrap();
    let in_name = session.inputs()[0].name().to_string();
    println!("session ({ep}) load {:.0} ms; inputs {:?}; outputs {:?}", t1.elapsed().as_secs_f64() * 1e3, session.inputs(), session.outputs());

    // region of the input photo to process
    let (rx, ry, rw, rh, nx, ny) = if sub == "full" {
        (0, 0, w, h, nx_full, ny_full)
    } else {
        let (nx, ny) = sub.split_once(',').map(|(x, y)| (x.parse::<usize>().unwrap(), y.parse::<usize>().unwrap())).unwrap();
        let (rw, rh) = ((nx - 1) * step + tile, (ny - 1) * step + tile);
        (w.saturating_sub(rw) / 2, h.saturating_sub(rh) / 2, rw.min(w), rh.min(h), nx, ny)
    };
    let (ow, hb) = (w * S, tile * S); // band: full output width, one tile tall, 4 floats (r*w, g*w, b*w, w) per pixel
    let stride = ow * 4;
    let mut band = vec![0f32; stride * hb];
    band.fill(1e-30); // touch every page, as a full run would
    let mut band_base = ry * S; // absolute output row of band row 0
    let crop = (1024.min(rw * S).min(rh * S)) as usize;
    let (cx, cy) = (rx * S + (rw * S - crop) / 2, ry * S + (rh * S - crop) / 2);
    let mut cropbuf = vec![0u8; crop * crop * 3];
    let mut sink = 0u64;
    let ramp = |i: usize, lo: bool, hi: bool| -> f32 {
        let n = ov * S;
        let mut v = 1.0;
        if lo && i < n {
            v = (i as f32 + 0.5) / n as f32;
        }
        if hi && i >= tile * S - n {
            v = v.min(((tile * S - 1 - i) as f32 + 0.5) / n as f32);
        }
        v
    };

    let (mut run_ms, mut all_ms): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
    let tw = Instant::now();
    let mut done = 0;
    for ty in 0..ny {
        let y0 = ry + (ty * step).min(rh - tile);
        // flush rows that no later tile will touch, then slide the band down
        let upto = y0 * S;
        if upto > band_base {
            for r in band_base..upto {
                if r < ry * S || r >= (ry + rh) * S {
                    continue;
                }
                let row = &band[(r - band_base) * stride..(r - band_base + 1) * stride];
                for x in rx * S..(rx + rw) * S {
                    let p = &row[x * 4..x * 4 + 4];
                    let px: [u8; 3] = [0, 1, 2].map(|c| ((p[c] / p[3]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                    sink = sink.wrapping_add(px[0] as u64 + px[1] as u64 * 3 + px[2] as u64 * 5);
                    if r >= cy && r < cy + crop && x >= cx && x < cx + crop {
                        let o = ((r - cy) * crop + x - cx) * 3;
                        cropbuf[o..o + 3].copy_from_slice(&px);
                    }
                }
            }
            let shift = upto - band_base;
            band.copy_within(shift.min(hb) * stride.., 0);
            let tail = hb.saturating_sub(shift) * stride;
            band[tail..].fill(1e-30);
            band_base = upto;
        }
        for tx in 0..nx {
            let ts = Instant::now();
            let x0 = rx + (tx * step).min(rw - tile);
            let mut inp = vec![0f32; 3 * tile * tile];
            for y in 0..tile {
                for x in 0..tile {
                    let p = img.get_pixel((x0 + x) as u32, (y0 + y) as u32);
                    for c in 0..3 {
                        inp[c * tile * tile + y * tile + x] = p[c] as f32 / 255.0;
                    }
                }
            }
            let tr = Instant::now();
            let t = Tensor::from_array(([1usize, 3, tile, tile], inp)).unwrap();
            let outs = session.run(ort::inputs![in_name.as_str() => t]).unwrap();
            let (shape, data) = outs[0].try_extract_tensor::<f32>().unwrap();
            assert_eq!(shape[2] as usize, tile * S, "output shape {shape:?}");
            run_ms.push(tr.elapsed().as_secs_f64() * 1e3);
            let (lo_x, hi_x, lo_y, hi_y) = (tx > 0, tx + 1 < nx, ty > 0, ty + 1 < ny);
            let tt = tile * S;
            for y in 0..tt {
                let wy = ramp(y, lo_y, hi_y);
                let bro = (y0 * S + y - band_base) * stride + x0 * S * 4;
                for x in 0..tt {
                    let wt = wy * ramp(x, lo_x, hi_x);
                    let o = bro + x * 4;
                    for c in 0..3 {
                        band[o + c] += data[c * tt * tt + y * tt + x] * wt;
                    }
                    band[o + 3] += wt;
                }
            }
            all_ms.push(ts.elapsed().as_secs_f64() * 1e3);
            done += 1;
            if done % 100 == 0 || done == nx * ny {
                println!("  {done}/{} tiles, {:.1} s", nx * ny, tw.elapsed().as_secs_f64());
                std::io::stdout().flush().ok();
            }
        }
    }
    // final flush (the rows from the last band that no tile will touch again)
    for r in band_base..(ry + rh) * S {
        let row = &band[(r - band_base) * stride..(r - band_base + 1) * stride];
        for x in rx * S..(rx + rw) * S {
            let p = &row[x * 4..x * 4 + 4];
            let px: [u8; 3] = [0, 1, 2].map(|c| ((p[c] / p[3]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            sink = sink.wrapping_add(px[0] as u64 + px[1] as u64 * 3 + px[2] as u64 * 5);
            if r >= cy && r < cy + crop && x >= cx && x < cx + crop {
                let o = ((r - cy) * crop + x - cx) * 3;
                cropbuf[o..o + 3].copy_from_slice(&px);
            }
        }
    }
    let wall = tw.elapsed().as_secs_f64();
    let n = run_ms.len() as f64;
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let mut sorted = run_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "tiles run {} in {:.1} s wall (all stages); model run per tile: mean {:.1} ms, median {:.1}, min {:.1}, max {:.1}; all stages per tile mean {:.1} ms (sink {sink})",
        run_ms.len(), wall, mean(&run_ms), sorted[sorted.len() / 2], sorted[0], sorted[sorted.len() - 1], mean(&all_ms)
    );
    let _ = n;
    if sub == "full" {
        println!("RESULT full run: {:.1} s for {total_tiles} tiles (tile loop, all stages)", wall);
    } else {
        println!(
            "RESULT extrapolated (from {} tiles): {:.1} s = {:.1} min for {total_tiles} tiles at {:.1} ms/tile all stages",
            run_ms.len(), mean(&all_ms) * total_tiles as f64 / 1e3, mean(&all_ms) * total_tiles as f64 / 6e4, mean(&all_ms)
        );
    }
    let mut f = std::fs::File::create(format!("{out}-crop.jpg")).unwrap();
    JpegEncoder::new_with_quality(&mut f, 92).write_image(&cropbuf, crop as u32, crop as u32, ExtendedColorType::Rgb8).unwrap();
    println!("crop {crop}x{crop} (output px, centre of the processed region) -> {out}-crop.jpg");
}
