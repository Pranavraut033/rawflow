//! K3: share-code size (S06 behaviour 11) and QR scan test images (behaviour 12).
//! Usage: k3 <presets dir> <out dir>. Writes images under <out dir>; prints markdown tables.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use flate2::{read::DeflateDecoder, write::{DeflateEncoder, ZlibEncoder}, Compression};
use image::{codecs::jpeg::JpegEncoder, imageops, ExtendedColorType, GrayImage, ImageEncoder};
use qrcode::{bits::Bits, types::{EcLevel, Version}, Color, QrCode};
use serde_json::{json, Map, Number, Value};
use std::{fs, io::{Read, Write}};

const MAX_CODE: usize = 2331; // QR version 40, EC level M, byte mode
const ORDER: &[&str] = &[
    "schema", "id", "name", "version", "description", "tags", "category", "normalize", "exposure_target_ev",
    "auto_wb", "look", "ops", "basic", "curve", "detail", "effects", "lut", "file", "input_space", "strength",
    "attribution", "authors", "role", "links", "license", "notes", "copyright", "trademark_note", "verified_by",
    "source_commit", "retrieved", "source_url", "license_url", "verified", "derived_from", "exposure_ev", "temp",
    "tint", "contrast", "skew", "highlights", "shadows", "whites", "blacks", "saturation", "vibrance", "hsl", "red",
    "orange", "yellow", "green", "aqua", "blue", "purple", "magenta", "h", "s", "l", "split_tone", "shadow_hue",
    "shadow_sat", "highlight_hue", "highlight_sat", "balance", "monochrome", "luma", "r", "g", "b", "clarity",
    "sharpen", "amount", "radius", "masking", "nr", "color", "fade", "vignette", "grain", "size",
];

fn rank(k: &str) -> usize {
    ORDER.iter().position(|o| *o == k).unwrap_or(ORDER.len())
}

/// Canonical minified JSON: keys in S06 §3.1 / S01 table order, no whitespace, every number printed as an f64
/// (as serde_json prints it) except `schema` and `rotate`.
fn canon(v: &Value, key: &str, out: &mut String) {
    match v {
        Value::Number(n) if key != "schema" && key != "rotate" => {
            out.push_str(&Number::from_f64(n.as_f64().unwrap()).unwrap().to_string())
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(x, key, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut ks: Vec<&String> = m.keys().collect();
            ks.sort_by(|a, b| (rank(a), a.as_str()).cmp(&(rank(b), b.as_str())));
            out.push('{');
            for (i, k) in ks.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push(':');
                canon(&m[*k], k, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn canon_str(v: &Value) -> String {
    let mut s = String::new();
    canon(v, "", &mut s);
    s
}

/// Drop zero numbers, false booleans and empty objects (defaults) from an op body.
fn prune(v: &mut Value) {
    if let Value::Object(m) = v {
        m.values_mut().for_each(prune);
        m.retain(|_, x| !(matches!(x, Value::Bool(false)) || x.as_f64() == Some(0.0) || x.as_object().is_some_and(|o| o.is_empty())));
    }
}

/// Schema 1 preset -> schema 2 (S06 §3.2), verbose attribution kept. No `category` (default `utility`).
fn migrate(v: &Value) -> Value {
    let id = v["id"].as_str().unwrap();
    let mut o = Map::new();
    o.insert("schema".into(), json!(2));
    for k in ["id", "name", "version", "description"] {
        if let Some(x) = v.get(k) {
            o.insert(k.into(), x.clone());
        }
    }
    if let Some(t) = v["tags"].as_array().filter(|t| !t.is_empty()) {
        o.insert("tags".into(), Value::Array(t.clone()));
    }
    let mut nm = Map::new();
    if let Some(e) = v["normalize"]["exposure_target_ev"].as_f64().filter(|e| *e != 0.0) {
        nm.insert("exposure_target_ev".into(), json!(e));
    }
    if let Some(a) = v["normalize"]["auto_wb"].as_str().filter(|a| *a != "assist") {
        nm.insert("auto_wb".into(), json!(a));
    }
    if !nm.is_empty() {
        o.insert("normalize".into(), Value::Object(nm));
    }
    let (mut basic, mut detail, mut effects) = (Map::new(), Map::new(), Map::new());
    for (k, x) in v["adjust"].as_object().into_iter().flatten() {
        match k.as_str() {
            "clarity" => detail.insert(k.clone(), x.clone()),
            "fade" | "vignette" => effects.insert(k.clone(), x.clone()),
            "grain" => effects.insert(k.clone(), json!({ "amount": x })),
            _ => basic.insert(k.clone(), x.clone()),
        };
    }
    let mut ops = vec![];
    for (name, m) in [("basic", basic), ("detail", detail), ("effects", effects)] {
        let mut m = Value::Object(m);
        prune(&mut m);
        if !m.as_object().unwrap().is_empty() {
            let mut op = Map::new();
            op.insert(name.into(), m);
            ops.push(Value::Object(op));
        }
    }
    if !ops.is_empty() {
        o.insert("look".into(), json!({ "ops": ops }));
    }
    if let Some(l) = v.get("lut") {
        o.insert("lut".into(), json!({ "file": format!("{id}.cube"), "input_space": l["input_space"], "strength": l["strength"] }));
    }
    let a = &v["attribution"];
    let mut at = Map::new();
    for k in ["authors", "license", "copyright", "trademark_note", "verified_by", "source_commit", "retrieved", "source_url", "license_url", "verified"] {
        if let Some(x) = a.get(k) {
            at.insert(k.into(), x.clone());
        }
    }
    let mut notes: Vec<String> = a["notes"].as_str().map(|s| vec![s.to_string()]).unwrap_or_default();
    let mut df = vec![];
    for d in a["derived_from"].as_array().into_iter().flatten() {
        df.push(json!({ "id": "", "version": "", "name": d["name"], "authors": [] }));
        for k in ["license", "source_url", "changes"] {
            if let Some(s) = d[k].as_str() {
                notes.push(s.to_string());
            }
        }
    }
    if !df.is_empty() {
        at.insert("derived_from".into(), Value::Array(df));
    }
    if !notes.is_empty() {
        at.insert("notes".into(), json!(notes.join("\n")));
    }
    o.insert("attribution".into(), Value::Object(at));
    Value::Object(o)
}

/// 0 = verbose (as stored), 1 = S06 as written (`verified` false, no `verified_by`), 2 = also no notes / trademark_note.
fn variant(p: &Value, kind: u8) -> Value {
    let mut p = p.clone();
    let at = p["attribution"].as_object_mut().unwrap();
    let drop: &[&str] = match kind {
        0 => &[],
        1 => &["verified", "verified_by"],
        _ => &["verified", "verified_by", "notes", "trademark_note"],
    };
    drop.iter().for_each(|k| {
        at.remove(*k);
    });
    p
}

/// `RF1.` + base64url(raw deflate level 9 + CRC-32 big endian). Returns (deflate+crc bytes, code).
fn code(json: &str) -> (usize, String) {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::new(9));
    e.write_all(json.as_bytes()).unwrap();
    let mut b = e.finish().unwrap();
    b.extend(crc32fast::hash(json.as_bytes()).to_be_bytes());
    (b.len(), format!("RF1.{}", URL_SAFE_NO_PAD.encode(&b)))
}

fn decode(code: &str) -> String {
    let b = URL_SAFE_NO_PAD.decode(code.strip_prefix("RF1.").unwrap()).unwrap();
    let (body, crc) = b.split_at(b.len() - 4);
    let mut s = String::new();
    DeflateDecoder::new(body).read_to_string(&mut s).unwrap();
    assert_eq!(crc32fast::hash(s.as_bytes()).to_be_bytes(), crc, "CRC mismatch");
    s
}

/// Round to `dec` decimals; a negative `dec` keeps the full f64.
fn r4(x: f64, dec: i32) -> f64 {
    if dec < 0 { x } else { (x * 10f64.powi(dec)).round() / 10f64.powi(dec) }
}

/// Worst-case v2 preset as the blueprint K3 row describes it: all basic sliders, 8 hues, four 16-point curves,
/// detail, grading (split tone), two authors, lineage (two parents with authors). Preset-valid fields only.
fn worst(full: i32) -> Value {
    let hues = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"];
    let mut hsl = Map::new();
    for (i, h) in hues.iter().enumerate() {
        let f = |k: usize| ((i * 37 + k * 19) % 81) as f64 - 40.0 + 0.5;
        hsl.insert(h.to_string(), json!({ "h": f(0), "s": f(1), "l": f(2) }));
    }
    let mut curve = Map::new();
    for (c, ch) in ["luma", "r", "g", "b"].iter().enumerate() {
        let pts: Vec<Value> = (0..16)
            .map(|i| {
                let x = if i == 0 { 0.0 } else if i == 15 { 1.0 } else { r4(i as f64 / 15.0, full) };
                let y = (x + 0.07 * (5.0 * x + c as f64 * 1.3).sin()).clamp(0.0, 1.0);
                json!([x, r4(y, full)])
            })
            .collect();
        curve.insert(ch.to_string(), Value::Array(pts));
    }
    let links = |n: &str| json!({ "website": format!("https://{n}.example.com"), "github": format!("https://github.com/{n}"), "instagram": format!("https://instagram.com/{n}"), "x": format!("https://x.com/{n}") });
    json!({
        "schema": 2, "id": "teal-orange-cinema-grade", "name": "Teal Orange Cinema Grade", "version": "1.2.3",
        "description": "A cool-shadow, warm-highlight grade for street and travel photos, with a gentle S-curve, controlled skin tones and a light film grain. Tuned on sunset and blue-hour frames.",
        "tags": ["cinematic", "teal", "orange", "warm", "film", "street", "night", "grade"], "category": "cinematic",
        "normalize": { "exposure_target_ev": 0.3, "auto_wb": "full" },
        "look": { "ops": [
            { "basic": { "exposure_ev": 0.65, "temp": -12.5, "tint": 7.5, "contrast": 18.5, "skew": -6.5, "highlights": -33.5,
                "shadows": 24.5, "whites": 9.5, "blacks": -14.5, "saturation": -8.5, "vibrance": 21.5, "hsl": hsl,
                "split_tone": { "shadow_hue": 212.5, "shadow_sat": 28.5, "highlight_hue": 38.5, "highlight_sat": 22.5, "balance": -12.5 },
                "monochrome": true } },
            { "curve": curve },
            { "detail": { "clarity": 14.5, "sharpen": { "amount": 45.5, "radius": 1.3, "masking": 22.5 }, "nr": { "luma": 18.5, "color": 25.5 } } },
            { "effects": { "vignette": -18.5, "fade": 7.5, "grain": { "amount": 12.5, "size": 1.8 } } } ] },
        "attribution": {
            "authors": [ { "name": "Alex Example", "role": "creator", "links": links("alexexample") }, { "name": "Sam Sample", "role": "colour tuning", "links": links("samsample") } ],
            "license": "CC-BY-4.0", "source_url": "https://example.com/presets/teal-orange-cinema-grade",
            "license_url": "https://creativecommons.org/licenses/by/4.0/", "copyright": "Copyright (c) 2026 Alex Example",
            "notes": "Starting recipe from a public tutorial, retuned on 40 sunset and blue-hour frames; the curve was flattened in the shadows to keep skin natural. Changes from the parent: warmer highlights, less saturation in the greens, added grain and a light vignette. Tested on Sony A6100 ARW files only.",
            "trademark_note": "Generic name; no affiliation with any film stock, camera or game.", "verified": true,
            "verified_by": "rawflow maintainers (licence file read at the source)",
            "derived_from": [
                { "id": "cinema-base", "version": "2.0.1", "name": "Cinema Base", "authors": ["Alex Example", "Sam Sample"] },
                { "id": "warm-street", "version": "1.0.0", "name": "Warm Street", "authors": ["Jo Demo"] } ] }
    })
}

/// `worst(dec)` with minimal strings (no description or tags, no links, no lineage authors): used to reach the
/// blueprint's "about 850 bytes" size class by lowering the curve precision.
fn lean(dec: i32) -> Value {
    let mut p = worst(dec);
    let o = p.as_object_mut().unwrap();
    o.remove("description");
    o.remove("tags");
    let at = o["attribution"].as_object_mut().unwrap();
    for a in at["authors"].as_array_mut().unwrap() {
        a.as_object_mut().unwrap().remove("links");
    }
    for d in at["derived_from"].as_array_mut().unwrap() {
        d["authors"] = json!([]);
    }
    p
}

fn push_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut c = crc32fast::Hasher::new();
    c.update(ty);
    c.update(data);
    out.extend(ty);
    out.extend(data);
    out.extend(c.finalize().to_be_bytes());
}

/// 8-bit greyscale PNG (no filter), written by hand so no PNG crate is needed.
fn png_gray(w: usize, h: usize, g: &[u8]) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, 0, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr);
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(9));
    for row in g.chunks(w) {
        z.write_all(&[0]).unwrap();
        z.write_all(row).unwrap();
    }
    push_chunk(&mut out, b"IDAT", &z.finish().unwrap());
    push_chunk(&mut out, b"IEND", &[]);
    out
}

/// Byte mode only, EC level M, smallest version that fits. Returns (version, modules per side, dark modules).
fn make_qr(code: &str) -> (i16, usize, Vec<bool>) {
    for v in 1..=40i16 {
        let mut bits = Bits::new(Version::Normal(v));
        if bits.push_byte_data(code.as_bytes()).is_err() || bits.push_terminator(EcLevel::M).is_err() {
            continue;
        }
        let q = QrCode::with_bits(bits, EcLevel::M).unwrap();
        return (v, q.width(), q.to_colors().iter().map(|c| *c == Color::Dark).collect());
    }
    panic!("code does not fit QR version 40-M ({} chars)", code.len());
}

/// S06 behaviour 12: exactly `px` wide, module size floor(px / (modules + 8)), centred on white.
fn qr_raster(dark: &[bool], w: usize, px: usize) -> Vec<u8> {
    let m = px / (w + 8);
    let off = (px - m * w) / 2;
    let mut g = vec![255u8; px * px];
    for y in 0..w * m {
        for x in 0..w * m {
            if dark[(y / m) * w + x / m] {
                g[(off + y) * px + off + x] = 0;
            }
        }
    }
    g
}

fn jpeg70(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut b = Vec::new();
    JpegEncoder::new_with_quality(&mut b, 70).write_image(g, w as u32, h as u32, ExtendedColorType::L8).unwrap();
    b
}

/// (grids found, any grid decoded to exactly `want`)
fn scan(g: &[u8], w: usize, h: usize, want: &str) -> (usize, bool) {
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| g[y * w + x]);
    let grids = p.detect_grids();
    let ok = grids.iter().any(|gr| gr.decode().is_ok_and(|(_, c)| c == want));
    (grids.len(), ok)
}

fn qr_tests(name: &str, code: &str, dir: &str) {
    let (ver, w, dark) = make_qr(code);
    let base = qr_raster(&dark, w, 1080);
    println!("\nQR `{name}`: {} chars, version {ver}, {w}x{w} modules, module size {} px at 1080 px", code.len(), 1080 / (w + 8));
    fs::write(format!("{dir}/{name}.code.txt"), code).unwrap();
    let mut phone = vec![255u8; 1170 * 2532];
    for y in 0..1080 {
        phone[(726 + y) * 1170 + 45..(726 + y) * 1170 + 45 + 1080].copy_from_slice(&base[y * 1080..(y + 1) * 1080]);
    }
    let small = imageops::resize(&GrayImage::from_raw(1080, 1080, base.clone()).unwrap(), 640, 640, imageops::FilterType::Lanczos3);
    let j1080 = jpeg70(&base, 1080, 1080);
    let j640 = jpeg70(small.as_raw(), 640, 640);
    fs::write(format!("{dir}/{name}-qr.png"), png_gray(1080, 1080, &base)).unwrap();
    fs::write(format!("{dir}/{name}-phone.png"), png_gray(1170, 2532, &phone)).unwrap();
    fs::write(format!("{dir}/{name}-social1080.jpg"), &j1080).unwrap();
    fs::write(format!("{dir}/{name}-social640.jpg"), &j640).unwrap();
    println!("| image | size px | file bytes | grids | decodes to the code |\n|---|---|---|---|---|");
    let luma = |b: &[u8]| image::load_from_memory_with_format(b, image::ImageFormat::Jpeg).unwrap().to_luma8();
    let (d1, d2) = (luma(&j1080), luma(&j640));
    let rows: [(&str, usize, usize, usize, (usize, bool)); 4] = [
        ("qr.png", 1080, 1080, png_gray(1080, 1080, &base).len(), scan(&base, 1080, 1080, code)),
        ("phone.png", 1170, 2532, png_gray(1170, 2532, &phone).len(), scan(&phone, 1170, 2532, code)),
        ("social1080.jpg", 1080, 1080, j1080.len(), scan(d1.as_raw(), 1080, 1080, code)),
        ("social640.jpg", 640, 640, j640.len(), scan(d2.as_raw(), 640, 640, code)),
    ];
    for (n, w, h, bytes, (grids, ok)) in rows {
        println!("| {name}-{n} | {w}x{h} | {bytes} | {grids} | {} |", if ok { "yes" } else { "NO" });
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (pdir, odir) = (&a[1], &a[2]);
    fs::create_dir_all(odir).unwrap();
    let mut names: Vec<String> = fs::read_dir(pdir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".json") && !["rules.json", "scenes.json", "scene-embeddings.json"].contains(&n.as_str()))
        .collect();
    names.sort();
    println!("| preset | file bytes | LUT | verbose: JSON B / code chars | S06 as written: JSON B / deflate+CRC B / code chars | no notes, trademark_note, verified_by: JSON B / deflate+CRC B / code chars | both <= {MAX_CODE} |\n|---|---|---|---|---|---|---|");
    let mut longest: (usize, String, String) = (0, String::new(), String::new());
    let mut c850: (usize, String, String) = (usize::MAX, String::new(), String::new()); // real preset whose S06 code is nearest 850 chars
    let mut entries: Vec<(String, usize, bool, Value)> = names
        .iter()
        .map(|n| {
            let raw = fs::read_to_string(format!("{pdir}/{n}")).unwrap();
            let v: Value = serde_json::from_str(&raw).unwrap();
            (n.trim_end_matches(".json").to_string(), raw.len(), v.get("lut").is_some(), migrate(&v))
        })
        .collect();
    entries.push(("LEAN-v2 (short strings, curves 2 decimals)".into(), 0, false, lean(2)));
    entries.push(("LEAN-v2 (short strings, curves 3 decimals)".into(), 0, false, lean(3)));
    entries.push(("WORST-v2 (4 decimals)".into(), 0, false, worst(4)));
    entries.push(("WORST-v2 (full-precision f64)".into(), 0, false, worst(-1)));
    for (n, fb, lut, p) in &entries {
        let c: Vec<(String, usize, String)> = (0..3)
            .map(|k| {
                let j = canon_str(&variant(p, k));
                let (d, cd) = code(&j);
                assert_eq!(decode(&cd), j, "round trip");
                (j, d, cd)
            })
            .collect();
        let ok = |i: usize| c[i].2.len() <= MAX_CODE;
        println!(
            "| {n} | {} | {} | {} / {} | {} / {} / {} | {} / {} / {} | {} |",
            if *fb == 0 { "-".into() } else { fb.to_string() },
            if *lut { "yes (file only)" } else { "no" },
            c[0].0.len(), c[0].2.len(), c[1].0.len(), c[1].1, c[1].2.len(), c[2].0.len(), c[2].1, c[2].2.len(),
            if ok(1) && ok(2) { "yes" } else { "NO" }
        );
        if *fb != 0 && (c850.1.is_empty() || c[1].2.len().abs_diff(850) < c850.2.len().abs_diff(850)) {
            c850 = (0, n.clone(), c[1].2.clone());
        }
        if !lut && *fb != 0 && c[1].2.len() > longest.0 {
            longest = (c[1].2.len(), n.clone(), c[1].2.clone());
        }
    }
    let w = &entries[entries.len() - 2].3;
    let wcode = code(&canon_str(&variant(w, 2)));
    // the LEAN row whose deflate+CRC size (notes dropped) is closest to the blueprint's 850 bytes
    let lcode = [4, 3]
        .map(|k| code(&canon_str(&variant(&entries[entries.len() - k].3, 2))))
        .into_iter()
        .min_by_key(|c| c.0.abs_diff(850))
        .unwrap();
    println!("\nQR inputs (notes dropped for the two synthetic ones): `lean` = LEAN-v2: {} deflate+CRC bytes, {} chars. `worst` = WORST-v2 (4 decimals): {} deflate+CRC bytes, {} chars. `longest` = longest real non-LUT preset in the S06 form: {} ({} chars).", lcode.0, lcode.1.len(), wcode.0, wcode.1.len(), longest.1, longest.0);
    qr_tests("lean", &lcode.1, odir);
    qr_tests("worst", &wcode.1, odir);
    qr_tests("longest", &longest.2, odir);
    println!("\n`c850` = the real preset whose S06 code is nearest 850 characters: {} ({} chars). It has a LUT, so it is a size test only: a LUT preset is never shared as a code.", c850.1, c850.2.len());
    qr_tests("c850", &c850.2, odir);
}
