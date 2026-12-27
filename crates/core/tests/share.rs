// SPDX-License-Identifier: GPL-3.0-or-later
//! S06 sharing (cluster P3): share files, codes, QR images, the credit view, and the path-level import and
//! export (S09 §3.8). Test names start with the case id.

mod common;

use base64::Engine;
use rawflow_core::edit::{self, EditDoc};
use rawflow_core::library::Library;
use rawflow_core::lut::Lut;
use rawflow_core::preset::{self, InstallOutcome, Preset, PresetError};
use rawflow_core::presets;
use rawflow_core::render::{develop, quantize8, set_exact_math};
use rawflow_core::share::{self, ExportKind};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;
const MIB: usize = 1024 * 1024;

// ---------- environment ----------

static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A temp data and cache dir for one test: `RAWFLOW_DATA_DIR` and `RAWFLOW_CACHE_DIR` point at it while
/// this lives, and no other `Env` of this binary exists meanwhile.
struct Env {
    _g: std::sync::MutexGuard<'static, ()>,
    root: PathBuf,
    old: [Option<std::ffi::OsString>; 2],
}

impl Env {
    fn new(tag: &str) -> Env {
        let g = ENV.lock().unwrap_or_else(|p| p.into_inner());
        let root = common::tmp_dir(tag).canonicalize().unwrap();
        let old = [
            std::env::var_os("RAWFLOW_DATA_DIR"),
            std::env::var_os("RAWFLOW_CACHE_DIR"),
        ];
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        presets::invalidate();
        Env { _g: g, root, old }
    }

    fn lib(&self) -> Library {
        Library::open_in(&self.root.join("data/library"), &self.root.join("cache")).unwrap()
    }

    /// `<data_dir>/presets`.
    fn user(&self) -> PathBuf {
        self.root.join("data/presets")
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for (k, v) in ["RAWFLOW_DATA_DIR", "RAWFLOW_CACHE_DIR"]
            .iter()
            .zip(&self.old)
        {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        presets::invalidate();
    }
}

/// Every file below `dir` with its bytes (directories as empty entries ending in `/`).
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let rel = e.path().strip_prefix(root).unwrap().display().to_string();
            if e.path().is_dir() {
                out.insert(format!("{rel}/"), Vec::new());
                walk(&e.path(), root, out);
            } else {
                out.insert(rel, std::fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

// ---------- presets and codes ----------

fn base(id: &str) -> Value {
    json!({
        "schema": 2, "id": id, "name": "Test One", "version": "1.0.0",
        "attribution": { "authors": [{ "name": "Tester" }] }
    })
}

fn parsed(v: &Value) -> Preset {
    preset::parse(&v.to_string()).unwrap()
}

fn simple(id: &str, contrast: f64) -> Preset {
    let mut v = base(id);
    v["look"] = json!({ "ops": [{ "basic": { "contrast": contrast } }] });
    parsed(&v)
}

fn cube() -> Vec<u8> {
    Lut::identity(2).to_cube().into_bytes()
}

fn lut_value(id: &str, file: &str) -> Value {
    let mut v = base(id);
    v["lut"] = json!({ "file": file, "input_space": "srgb_display", "strength": 0.8 });
    v
}

fn lut_preset(id: &str) -> Preset {
    parsed(&lut_value(id, "luts/x.cube"))
}

#[track_caller]
fn code_of<T: std::fmt::Debug>(r: Result<T, PresetError>) -> &'static str {
    match r {
        Err(e) => e.code(),
        Ok(v) => panic!("expected an error, got {v:?}"),
    }
}

/// A code of `json` as written, with a correct CRC.
fn make_code(json: &[u8]) -> String {
    let mut b = miniz_oxide::deflate::compress_to_vec(json, 6);
    b.extend_from_slice(&crc32fast::hash(json).to_be_bytes());
    encode(&b)
}

fn encode(bytes: &[u8]) -> String {
    format!("RF1.{}", B64.encode(bytes))
}

fn body(code: &str) -> &str {
    let rest = code
        .strip_prefix("RF1.")
        .or_else(|| code.strip_prefix("RF2."));
    rest.unwrap()
}

fn decode(code: &str) -> Vec<u8> {
    B64.decode(body(code)).unwrap()
}

fn valid_code() -> String {
    share::to_code(&simple("t-code", 20.0)).unwrap()
}

/// Whether two presets are the same content (no LUTs).
fn same(a: &Preset, b: &Preset) -> bool {
    preset::same(a, None, b, None)
}

// ---------- a seeded generator (as tests/edit_model.rs) ----------

struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self) -> bool {
        self.below(2) == 0
    }
    fn word(&mut self, max: u64) -> String {
        const SET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let n = 1 + self.below(max);
        (0..n)
            .map(|_| SET[self.below(SET.len() as u64) as usize] as char)
            .collect()
    }
}

const CATEGORIES: [&str; 11] = [
    "film-colour",
    "black-and-white",
    "portrait",
    "landscape",
    "cinematic",
    "vintage",
    "travel-street",
    "food-lifestyle",
    "night",
    "warm-cool",
    "utility",
];

/// A valid parametric preset (no LUT) as JSON.
fn generated(g: &mut Lcg, i: usize) -> Value {
    let mut v = json!({
        "schema": 2,
        "id": format!("gen-{i}-{}", g.word(12)),
        "name": format!("{} {}", g.word(10), ["Dusk", "É", "日本", "Café"][g.below(4) as usize]),
        "version": format!("{}.{}.{}", g.below(100), g.below(100), g.below(100)),
        "attribution": { "authors": [{ "name": g.word(20) }] }
    });
    if g.chance() {
        v["description"] = json!(format!("{} {}", g.word(30), g.word(30)));
    }
    if g.chance() {
        v["tags"] = json!((0..g.below(5)).map(|_| g.word(10)).collect::<Vec<_>>());
    }
    v["category"] = json!(CATEGORIES[g.below(11) as usize]);
    if g.chance() {
        let auto_wb = ["off", "assist", "full"][g.below(3) as usize];
        v["normalize"] = json!({
            "exposure_target_ev": g.range(-20, 20) as f64 / 10.0,
            "auto_wb": auto_wb
        });
    }
    let mut ops = Vec::new();
    let mut basic = json!({
        "exposure_ev": g.range(-30, 30) as f64 / 10.0,
        "contrast": g.range(-100, 100),
        "saturation": g.range(-100, 100),
        "vibrance": g.range(-100, 100),
        "highlights": g.range(-100, 100)
    });
    if g.chance() {
        basic["hsl"] = json!({ "orange": {
            "h": g.range(-50, 50), "s": g.range(-50, 50), "l": g.range(-50, 50)
        } });
    }
    if g.chance() {
        basic["split_tone"] = json!({
            "shadow_hue": g.range(0, 360), "shadow_sat": g.range(0, 100),
            "highlight_hue": g.range(0, 360), "highlight_sat": g.range(0, 100),
            "balance": g.range(-50, 50)
        });
    }
    ops.push(json!({ "basic": basic }));
    if g.chance() {
        ops.push(json!({ "curve": { "luma": [
            [0, g.range(0, 5) as f64 / 100.0],
            [g.range(10, 90) as f64 / 100.0, g.range(5, 95) as f64 / 100.0],
            [1, 1]
        ] } }));
    }
    if g.chance() {
        ops.push(json!({ "detail": { "clarity": g.range(-50, 50) } }));
    }
    if g.chance() {
        ops.push(json!({ "effects": { "vignette": g.range(-50, 50), "fade": g.range(0, 50) } }));
    }
    v["look"] = json!({ "ops": ops });
    let mut a = json!({ "authors": [{
        "name": g.word(20), "role": g.word(10),
        "links": { "website": "https://example.org/x", "x": null }
    }], "license": "CC0-1.0" });
    if g.chance() {
        a["notes"] = json!(format!("{}\n{}", g.word(40), g.word(40)));
    }
    if g.chance() {
        a["derived_from"] = json!([{
            "id": g.word(10), "version": "1.0.0", "name": g.word(20), "authors": [g.word(10)]
        }]);
    }
    v["attribution"] = a;
    v
}

// ---------- zip by hand ----------

#[derive(Clone)]
struct Ze {
    name: String,
    stored: Vec<u8>,
    method: u16,
    flags: u16,
    crc: u32,
    size: u32,
    csize: u32,
    local_name: String,
    local_size: Option<u32>,
    /// Flag bit 3: the local header holds no CRC and sizes (zeros).
    descriptor: bool,
    extra: Vec<u8>,
}

impl Ze {
    fn stored(name: &str, data: &[u8]) -> Ze {
        Ze {
            name: name.to_string(),
            stored: data.to_vec(),
            method: 0,
            flags: 0,
            crc: crc32fast::hash(data),
            size: data.len() as u32,
            csize: data.len() as u32,
            local_name: name.to_string(),
            local_size: None,
            descriptor: false,
            extra: Vec::new(),
        }
    }

    fn deflated(name: &str, data: &[u8]) -> Ze {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        Ze {
            method: 8,
            csize: packed.len() as u32,
            stored: packed,
            ..Ze::stored(name, data)
        }
    }
}

fn zip(es: &[Ze]) -> Vec<u8> {
    zip_with(es, &[])
}

/// A zip of `es`; `gap` sits between the central directory and the end record.
fn zip_with(es: &[Ze], gap: &[u8]) -> Vec<u8> {
    zip_full(es, 0, gap, &[])
}

/// A zip of `es` with `pad` zero bytes before the central directory, `gap` after it and `comment` at the end.
fn zip_full(es: &[Ze], pad: usize, gap: &[u8], comment: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in es {
        let offset = out.len() as u32;
        let flags = e.flags | if e.descriptor { 8 } else { 0 };
        let (lcrc, lc, ls) = match (e.local_size, e.descriptor) {
            (Some(s), _) => (e.crc, s, s),
            (None, true) => (0, 0, 0),
            (None, false) => (e.crc, e.csize, e.size),
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, flags, e.method, 0, 0x21] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [lcrc, lc, ls] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(e.local_name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(e.local_name.as_bytes());
        out.extend_from_slice(&e.stored);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        for v in [20u16, 20, flags, e.method, 0, 0x21] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [e.crc, e.csize, e.size] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [e.name.len() as u16, e.extra.len() as u16, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(e.name.as_bytes());
        central.extend_from_slice(&e.extra);
    }
    out.resize(out.len() + pad, 0);
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(gap);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, es.len() as u16, es.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
    out.extend_from_slice(comment);
    out
}

/// `preset.json` naming `file` and `cube_name` holding an identity LUT.
fn good_entries(file: &str, cube_name: &str) -> Vec<Ze> {
    vec![
        Ze::deflated(
            "preset.json",
            lut_value("t-lut", file).to_string().as_bytes(),
        ),
        Ze::stored(cube_name, &cube()),
    ]
}

fn good_zip() -> Vec<u8> {
    zip(&good_entries("t-lut.cube", "t-lut.cube"))
}

/// The good zip with zero bytes before its central directory, `total` bytes in all.
fn padded_zip(total: usize) -> Vec<u8> {
    let pad = total - good_zip().len();
    let z = zip_full(&good_entries("t-lut.cube", "t-lut.cube"), pad, &[], &[]);
    assert_eq!(z.len(), total);
    z
}

// ---------- QR helpers ----------

fn qr_image(s: &str, px: u32) -> image::GrayImage {
    image::load_from_memory(&share::to_qr_png(s, px).unwrap())
        .unwrap()
        .into_luma8()
}

fn png_of(img: &image::GrayImage) -> Vec<u8> {
    let mut v = Vec::new();
    img.write_to(&mut Cursor::new(&mut v), image::ImageFormat::Png)
        .unwrap();
    v
}

fn jpeg_of(img: &image::GrayImage) -> Vec<u8> {
    let mut v = Vec::new();
    img.write_to(&mut Cursor::new(&mut v), image::ImageFormat::Jpeg)
        .unwrap();
    v
}

/// The texts of the QR codes `rqrr` decodes in `img`, in its order.
fn qr_texts(img: &image::GrayImage) -> Vec<String> {
    let (w, h) = img.dimensions();
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| {
        img.get_pixel(x as u32, y as u32).0[0]
    });
    p.detect_grids()
        .into_iter()
        .filter_map(|g| g.decode().ok().map(|d| d.1))
        .collect()
}

/// `tiles` (each 256 px square) laid out `cols` per row on white, in cells of 448 px so no two codes touch.
fn sheet(tiles: &[image::GrayImage], cols: u32) -> image::GrayImage {
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut canvas = image::GrayImage::from_pixel(cols * 448, rows * 448, image::Luma([255]));
    for (i, t) in tiles.iter().enumerate() {
        let (c, r) = (i as u32 % cols, i as u32 / cols);
        image::imageops::replace(
            &mut canvas,
            t,
            i64::from(c * 448 + 96),
            i64::from(r * 448 + 96),
        );
    }
    canvas
}

// ======================================================================
// S06-A27 .. A30: files
// ======================================================================

#[test]
fn s06_a27_a_preset_without_a_lut_is_its_json_and_reads_back_the_same() {
    let mut g = Lcg(27);
    for i in 0..60 {
        let p = parsed(&generated(&mut g, i));
        let bytes = share::to_file(&p, None).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.starts_with('{'));
        let back = share::from_file(&bytes).unwrap();
        assert!(back.lut.is_none());
        assert!(same(&back.preset, &p), "{text}");
    }
}

#[test]
fn s06_a28_a_preset_with_a_lut_is_a_zip_of_two_entries_that_reads_back_the_same() {
    let p = lut_preset("t-lut");
    let c = cube();
    let bytes = share::to_file(&p, Some(&c)).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    // The end record counts 2 entries; both names are in the file.
    let n = bytes.len();
    assert_eq!(u16::from_le_bytes([bytes[n - 12], bytes[n - 11]]), 2);
    for name in ["preset.json", "t-lut.cube"] {
        assert!(bytes.windows(name.len()).any(|w| w == name.as_bytes()));
    }
    let back = share::from_file(&bytes).unwrap();
    assert!(preset::same(
        &back.preset,
        back.lut.as_deref(),
        &p,
        Some(&c)
    ));
    assert_eq!(back.lut.as_deref(), Some(c.as_slice()));
    assert_eq!(back.preset.lut.unwrap().file, "t-lut.cube");
    // A LUT without `lut`, or `lut` without a LUT, cannot be shared.
    assert_eq!(code_of(share::to_file(&p, None)), "E_PRESET_INVALID");
    assert_eq!(
        code_of(share::to_file(&simple("t-one", 1.0), Some(&c))),
        "E_PRESET_INVALID"
    );
}

#[test]
fn s06_a29_a_zip_with_a_third_entry_a_bad_name_or_no_cube_is_an_archive_error() {
    share::from_file(&good_zip()).unwrap();
    let mut third = good_entries("t-lut.cube", "t-lut.cube");
    third.push(Ze::stored("readme.txt", b"hi"));
    assert_eq!(code_of(share::from_file(&zip(&third))), "E_SHARE_ARCHIVE");
    let up = good_entries("x.cube", "../x.cube");
    assert_eq!(code_of(share::from_file(&zip(&up))), "E_SHARE_ARCHIVE");
    let named = good_entries("../x.cube", "x.cube");
    assert_eq!(code_of(share::from_file(&zip(&named))), "E_SHARE_ARCHIVE");
    let mut none = good_entries("t-lut.cube", "t-lut.cube");
    none[1] = Ze::stored("readme.txt", b"hi");
    assert_eq!(code_of(share::from_file(&zip(&none))), "E_SHARE_ARCHIVE");
    // The LUT in the zip is not the one `lut.file` names.
    let other = good_entries("a.cube", "b.cube");
    assert_eq!(code_of(share::from_file(&zip(&other))), "E_SHARE_ARCHIVE");
}

#[test]
fn s06_a30_size_limits_of_a_zip_and_its_cube() {
    // A zip of 8 MiB + 1 byte.
    // (a well-formed zip padded to that size, so only the size rule refuses it; 8 MiB exactly passes it)
    assert_eq!(
        code_of(share::from_file(&padded_zip(8 * MIB + 1))),
        "E_SHARE_ARCHIVE"
    );
    assert!(share::from_file(&padded_zip(8 * MIB)).is_ok());
    // A `.cube` of 5 MiB + 1 byte.
    let mut es = good_entries("t-lut.cube", "t-lut.cube");
    es[1] = Ze::stored("t-lut.cube", &vec![b'0'; 5 * MIB + 1]);
    assert_eq!(code_of(share::from_file(&zip(&es))), "E_SHARE_ARCHIVE");
    // 5 MiB exactly is not refused for its size (this one is not a LUT).
    es[1] = Ze::stored("t-lut.cube", &vec![b'0'; 5 * MIB]);
    assert_eq!(code_of(share::from_file(&zip(&es))), "E_PRESET_INVALID");
    // LUT_3D_SIZE 66.
    es[1] = Ze::stored("t-lut.cube", b"LUT_3D_SIZE 66\n");
    assert_eq!(code_of(share::from_file(&zip(&es))), "E_PRESET_INVALID");
}

// ======================================================================
// S06-A31 .. A40, A71 .. A75: codes
// ======================================================================

#[test]
fn s06_a31_a_code_is_rf1_and_base64url_of_deflate_and_crc() {
    let p = simple("t-code", 20.0);
    let code = share::to_code(&p).unwrap();
    assert!(code.starts_with("RF1."));
    assert!(body(&code)
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    let bytes = decode(&code);
    let (stream, crc) = bytes.split_at(bytes.len() - 4);
    let json = miniz_oxide::inflate::decompress_to_vec(stream).unwrap();
    assert_eq!(crc, crc32fast::hash(&json).to_be_bytes());
    assert_eq!(
        std::str::from_utf8(&json).unwrap(),
        preset::to_canonical_json(&p)
    );
    assert_eq!(
        preset::parse(std::str::from_utf8(&json).unwrap()).unwrap(),
        p
    );
}

#[test]
fn s06_a32_a_code_reads_back_the_same_preset() {
    let mut g = Lcg(32);
    for i in 0..60 {
        let p = parsed(&generated(&mut g, i));
        let code = share::to_code(&p).unwrap();
        let back = share::from_code(&code).unwrap();
        assert!(same(&back, &p), "{code}");
    }
}

#[test]
fn s06_a33_a_changed_character_is_corrupt() {
    let code = valid_code();
    let at = "RF1.".len() + 19;
    let c = code.as_bytes()[at];
    let swapped = if c == b'A' { 'B' } else { 'A' };
    let bad = format!("{}{swapped}{}", &code[..at], &code[at + 1..]);
    assert_eq!(code_of(share::from_code(&bad)), "E_SHARE_CORRUPT");
}

#[test]
fn s06_a34_a_wrong_prefix_is_corrupt() {
    let b = body(&valid_code()).to_string();
    for s in [
        format!("XF1.{b}"),
        format!("rf1.{b}"),
        b.clone(),
        String::new(),
    ] {
        assert_eq!(code_of(share::from_code(&s)), "E_SHARE_CORRUPT", "{s}");
    }
}

#[test]
fn s06_a35_a_newer_code_is_newer() {
    let b = body(&valid_code()).to_string();
    for n in ["3", "99"] {
        assert_eq!(
            code_of(share::from_code(&format!("RF{n}.{b}"))),
            "E_SHARE_NEWER"
        );
    }
}

/// S06-A35: a preset that needs schema 3 is an `RF2.` code, which a build that reads only schema 2 answers with
/// "newer" instead of "damaged"; both numbers are read.
#[test]
fn s06_a35_schema_3_is_an_rf2_code() {
    let old = simple("t-code", 20.0);
    let mut new = serde_json::to_value(&old).unwrap();
    new["look"]["ops"] = json!([{ "basic": { "split_tone": { "midtone_sat": 20 } } }]);
    let new = parsed(&new);
    assert_eq!((old.schema, new.schema), (2, 3));
    for (p, prefix) in [(old, "RF1."), (new, "RF2.")] {
        let code = share::to_code(&p).unwrap();
        assert!(code.starts_with(prefix), "{code}");
        assert_eq!(share::from_code(&code).unwrap(), p);
    }
}

#[test]
fn s06_a36_bad_base64_and_bad_deflate_are_corrupt() {
    for s in ["RF1.!!!!", "RF1.________"] {
        assert_eq!(code_of(share::from_code(s)), "E_SHARE_CORRUPT", "{s}");
    }
}

#[test]
fn s06_a37_a_flipped_crc_bit_is_corrupt() {
    let mut bytes = decode(&valid_code());
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    assert_eq!(
        code_of(share::from_code(&encode(&bytes))),
        "E_SHARE_CORRUPT"
    );
}

#[test]
fn s06_a38_a_bomb_is_too_large() {
    let zeros = vec![0u8; 1_000_000];
    let mut b = miniz_oxide::deflate::compress_to_vec(&zeros, 9);
    assert!(b.len() < 2_000, "{}", b.len());
    b.extend_from_slice(&crc32fast::hash(&zeros).to_be_bytes());
    assert_eq!(code_of(share::from_code(&encode(&b))), "E_SHARE_TOO_LARGE");
}

#[test]
fn s06_a39_whitespace_is_ignored_and_the_json_is_validated() {
    let p = simple("t-ws", 20.0);
    let code = share::to_code(&p).unwrap();
    let mut messy = String::from("  \t\n");
    for (i, line) in code.as_bytes().chunks(40).enumerate() {
        messy.push_str(std::str::from_utf8(line).unwrap());
        messy.push_str(["\r\n", " ", "\t", "\n \t "][i % 4]);
    }
    assert_eq!(
        share::from_code(&messy).unwrap(),
        share::from_code(&code).unwrap()
    );
    let mut v = base("t-bad");
    v["look"] = json!({ "ops": [{ "basic": { "contrast": 150 } }] });
    assert_eq!(
        code_of(share::from_code(&make_code(v.to_string().as_bytes()))),
        "E_PRESET_INVALID"
    );
}

#[test]
fn s06_a40_a_lut_preset_is_not_a_code_and_a_long_one_is_too_large() {
    let luts: Vec<_> = presets::list()
        .into_iter()
        .filter(|e| e.has_lut)
        .map(|e| e.id)
        .collect();
    assert_eq!(luts.len(), 5, "{luts:?}");
    for id in luts {
        let p = presets::find(&id).unwrap().preset;
        let e = share::to_code(&p).unwrap_err();
        assert_eq!(e.code(), "E_SHARE_LUT", "{id}");
        assert_eq!(e.to_string(), "Share this preset as a file.");
    }
    let long = "A".repeat(16_385);
    assert_eq!(code_of(share::from_code(&long)), "E_SHARE_TOO_LARGE");
}

/// A valid code whose body is `m` modulo 4 characters long.
fn code_with_body_mod(m: usize) -> String {
    let mut g = Lcg(71);
    for n in 1..280 {
        let mut v = base("t-mod");
        v["description"] = json!(g.word(n));
        let code = share::to_code(&parsed(&v)).unwrap();
        if body(&code).len() % 4 == m {
            return code;
        }
    }
    panic!("no code of length {m} mod 4");
}

#[test]
fn s06_a71_padding_odd_length_and_trailing_bits_are_corrupt() {
    let c0 = code_with_body_mod(0);
    share::from_code(&c0).unwrap();
    assert_eq!(
        code_of(share::from_code(&format!("{c0}="))),
        "E_SHARE_CORRUPT"
    );
    assert_eq!(
        code_of(share::from_code(&format!("{c0}A"))),
        "E_SHARE_CORRUPT"
    );
    let c2 = code_with_body_mod(2);
    share::from_code(&c2).unwrap();
    // The last character carries 4 unused bits; `B` sets one of them.
    let bad = format!("{}B", &c2[..c2.len() - 1]);
    assert_eq!(code_of(share::from_code(&bad)), "E_SHARE_CORRUPT");
}

#[test]
fn s06_a72_a_short_body_and_a_byte_before_the_crc_are_corrupt() {
    assert_eq!(
        code_of(share::from_code(&encode(&[1, 2, 3, 4]))),
        "E_SHARE_CORRUPT"
    );
    let mut bytes = decode(&valid_code());
    bytes.insert(bytes.len() - 4, 0);
    assert_eq!(
        code_of(share::from_code(&encode(&bytes))),
        "E_SHARE_CORRUPT"
    );
}

#[test]
fn s06_a73_raw_and_cleaned_length_limits() {
    let bad_prefix = "X".repeat(32_769);
    assert_eq!(code_of(share::from_code(&bad_prefix)), "E_SHARE_TOO_LARGE");
    let long = format!("RF1.{}", "A".repeat(16_381));
    assert_eq!(long.len(), 16_385);
    assert_eq!(code_of(share::from_code(&long)), "E_SHARE_TOO_LARGE");
    let code = valid_code();
    let mut padded = String::new();
    let per = 20_000 / code.len() / 2 + 1;
    for ch in code.chars() {
        padded.push(ch);
        padded.push_str(&" \n".repeat(per));
    }
    assert!(
        padded.len() > 20_000 && padded.len() <= 32_768,
        "{}",
        padded.len()
    );
    assert_eq!(
        share::from_code(&padded).unwrap(),
        share::from_code(&code).unwrap()
    );
}

#[test]
fn s06_a74_prefix_grammar() {
    let b = body(&valid_code()).to_string();
    for s in [
        format!("RF0.{b}"),
        format!("RF01.{b}"),
        format!("RF.{b}"),
        format!("RF12345.{b}"),
        "RF1".to_string(),
        format!("RF1{b}"),
        format!("Rx1.{b}"),
    ] {
        assert_eq!(code_of(share::from_code(&s)), "E_SHARE_CORRUPT", "{s}");
    }
    assert_eq!(
        code_of(share::from_code(&format!("RF1000.{b}"))),
        "E_SHARE_NEWER"
    );
}

#[test]
fn s06_a75_only_schema_2_without_a_lut_is_a_code() {
    let v1 = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/presets/film-grain-mono-v1.json"),
    )
    .unwrap();
    preset::parse(std::str::from_utf8(&v1).unwrap()).unwrap();
    assert_eq!(
        code_of(share::from_code(&make_code(&v1))),
        "E_SHARE_CORRUPT"
    );
    let with_lut = lut_value("t-lut", "x.cube").to_string();
    assert_eq!(
        code_of(share::from_code(&make_code(with_lut.as_bytes()))),
        "E_SHARE_CORRUPT"
    );
}

// ======================================================================
// S06-A41, A42, A62, A68: QR
// ======================================================================

fn text_of(n: usize, seed: u64) -> String {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut g = Lcg(seed);
    (0..n).map(|_| SET[g.below(64) as usize] as char).collect()
}

#[test]
fn s06_a41_the_longest_string_makes_a_qr_that_decodes_and_one_more_does_not() {
    let s = text_of(2_331, 41);
    let img = qr_image(&s, 1024);
    assert_eq!(qr_texts(&img), vec![s]);
    assert_eq!(
        code_of(share::to_qr_png(&text_of(2_332, 41), 768)),
        "E_SHARE_QR_TOO_LONG"
    );
    assert_eq!(
        share::to_qr_png(&text_of(2_332, 41), 768)
            .unwrap_err()
            .to_string(),
        "This preset is too detailed for a QR code. Share the code or the file."
    );
}

#[test]
fn s06_a42_png_and_jpeg_qr_codes_read_and_other_images_do_not() {
    let p = simple("t-qr", 20.0);
    let code = share::to_code(&p).unwrap();
    let img = qr_image(&code, 768);
    assert_eq!(share::from_qr_image(&png_of(&img)).unwrap(), p);
    assert_eq!(share::from_qr_image(&jpeg_of(&img)).unwrap(), p);
    let blank = image::GrayImage::from_pixel(300, 300, image::Luma([255]));
    assert_eq!(
        code_of(share::from_qr_image(&png_of(&blank))),
        "E_QR_NOT_FOUND"
    );
    let hello = qr_image("hello", 512);
    assert_eq!(
        code_of(share::from_qr_image(&png_of(&hello))),
        "E_SHARE_CORRUPT"
    );
}

#[test]
fn s06_a62_the_png_is_px_wide_and_two_codes_give_the_second() {
    for px in [256u32, 768, 2048] {
        let png = share::to_qr_png("RF1.abc", px).unwrap();
        let (w, h) = image::ImageReader::with_format(Cursor::new(&png), image::ImageFormat::Png)
            .into_dimensions()
            .unwrap();
        assert_eq!((w, h), (px, px));
    }
    for px in [255u32, 2049] {
        let e = share::to_qr_png("RF1.abc", px).unwrap_err();
        assert_eq!(e.code(), "E_PRESET_INVALID");
        assert_eq!(e.detail()["path"], "px");
    }
    // A valid QR PNG with garbage after its IEND, 20 MiB + 1 byte in all; 20 MiB exactly still reads.
    let p = simple("t-two", 33.0);
    let png = share::to_qr_png(&share::to_code(&p).unwrap(), 512).unwrap();
    for (len, ok) in [(20 * MIB, true), (20 * MIB + 1, false)] {
        let mut big = png.clone();
        big.resize(len, 0xAA);
        match share::from_qr_image(&big) {
            Ok(got) => assert!(ok && got == p),
            Err(e) => assert!(!ok && e.code() == "E_QR_NOT_FOUND", "{e}"),
        }
    }
    // Two codes, `hello` first or second, left or above.
    let tile = |s: &str| qr_image(s, 256);
    let good = tile(&share::to_code(&p).unwrap());
    for (tiles, cols) in [
        (vec![tile("hello"), good.clone()], 2),
        (vec![good.clone(), tile("hello")], 2),
        (vec![tile("hello"), good.clone()], 1),
        (vec![good, tile("hello")], 1),
    ] {
        let png = png_of(&sheet(&tiles, cols));
        assert_eq!(share::from_qr_image(&png).unwrap(), p);
    }
}

#[test]
fn s06_a68_other_formats_big_images_and_the_ninth_code_are_not_found() {
    let mut gif = b"GIF89a".to_vec();
    gif.resize(200, 0);
    let mut bmp = b"BM".to_vec();
    bmp.resize(200, 0);
    for bytes in [gif, bmp, b"\xff\xd8\xff not a jpeg".to_vec(), Vec::new()] {
        assert_eq!(code_of(share::from_qr_image(&bytes)), "E_QR_NOT_FOUND");
    }
    // 4,001 x 4,001 = 16,008,001 pixels holding a valid code is refused before decoding; 4,000 x 4,000
    // = 16,000,000 with the same code reads.
    let q = simple("t-huge", 55.0);
    let code = qr_image(&share::to_code(&q).unwrap(), 512);
    for (side, ok) in [(4_000u32, true), (4_001, false)] {
        let mut canvas = image::GrayImage::from_pixel(side, side, image::Luma([255]));
        image::imageops::replace(&mut canvas, &code, 100, 100);
        let png = png_of(&canvas);
        // This is about size, not speed: a debug build on a slow machine needs more than the app's 5 s.
        let t = std::time::Instant::now();
        let got = share::from_qr_image_within(&png, std::time::Duration::from_secs(120));
        eprintln!("S06-A68 {side} px: {:?}", t.elapsed());
        match got {
            Ok(got) => assert!(ok && got == q),
            Err(e) => assert!(!ok && e.code() == "E_QR_NOT_FOUND", "{side}: {e}"),
        }
    }
    // Nine codes, eight holding `hello` and one a valid code: put the valid one at each place. The
    // decoder returns the codes in an order of its own; the valid code is read from the first eight
    // places and not from the ninth.
    let p = simple("t-nine", 44.0);
    let good = qr_image(&share::to_code(&p).unwrap(), 256);
    let hello = qr_image("hello", 256);
    let mut read = 0;
    let mut refused = Vec::new();
    for at in 0..9 {
        let tiles: Vec<_> = (0..9)
            .map(|i| if i == at { good.clone() } else { hello.clone() })
            .collect();
        // One column: `rqrr` loses codes that sit in a grid of rows and columns.
        let sheet = sheet(&tiles, 1);
        assert_eq!(qr_texts(&sheet).len(), 9, "the decoder sees 9 codes");
        match share::from_qr_image(&png_of(&sheet)) {
            Ok(got) => {
                assert_eq!(got, p);
                read += 1;
            }
            Err(e) => refused.push(e.code()),
        }
    }
    // The eighth code is read; with the valid code ninth only `hello` was read: the first text is
    // tried as a code (STATE entry 126).
    assert_eq!(read, 8, "{refused:?}");
    assert_eq!(refused, ["E_SHARE_CORRUPT"]);
}

#[test]
fn s06_a42_a_code_with_leading_space_in_a_qr_is_read() {
    let p = simple("t-space", 21.0);
    let text = format!(" {}", share::to_code(&p).unwrap());
    let png = png_of(&qr_image(&text, 768));
    assert_eq!(share::from_qr_image(&png).unwrap(), p);
}

#[test]
fn s06_a68_a_picture_full_of_finder_patterns_is_given_up() {
    // Finder squares with their quiet zone (9 modules a tile), 4 px a module, over 800 x 800: ~480
    // candidate patterns, which `rqrr` alone searches for minutes.
    let img = image::GrayImage::from_fn(800, 800, |x, y| {
        let (a, b) = ((x / 4 % 9) as i32 - 4, (y / 4 % 9) as i32 - 4);
        let d = a.abs().max(b.abs());
        image::Luma([if d == 3 || d <= 1 { 0 } else { 255 }])
    });
    let t = std::time::Instant::now();
    assert_eq!(
        code_of(share::from_qr_image(&png_of(&img))),
        "E_QR_NOT_FOUND"
    );
    // The search stops itself at the 5 s deadline: no thread is left running.
    assert!(t.elapsed().as_secs() < 8, "{:?}", t.elapsed());
}

// ======================================================================
// S06-A43 .. A45, A63, A77: credit, nothing installed, trademark
// ======================================================================

#[test]
fn s06_a43_reading_a_share_leaves_the_user_folder_unchanged() {
    let env = Env::new("s06-a43");
    let lib = env.lib();
    let kept = simple("kept-one", 5.0);
    preset::install(&lib, kept, None).unwrap();
    let before = snapshot(&env.user());
    let p = simple("t-share", 20.0);
    let code = share::to_code(&p).unwrap();
    share::from_code(&code).unwrap();
    share::from_file(&share::to_file(&p, None).unwrap()).unwrap();
    share::from_file(&share::to_file(&lut_preset("t-lut"), Some(&cube())).unwrap()).unwrap();
    share::from_qr_image(&png_of(&qr_image(&code, 768))).unwrap();
    let dir = env.root.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.rawflowpreset"),
        share::to_file(&p, None).unwrap(),
    )
    .unwrap();
    share::import_path(dir.join("a.rawflowpreset")).unwrap();
    assert_eq!(snapshot(&env.user()), before);
}

fn credit_preset() -> Preset {
    let mut v = base("t-credit");
    v["description"] = json!("A description");
    v["attribution"] = json!({
        "authors": [
            { "name": "Ann", "role": "Colourist", "links": {
                "web": "https://example.org", "js": "javascript:alert(1)",
                "file": "file:///etc/passwd", "none": null } },
            { "name": "Bob" }
        ],
        "license": "CC-BY-4.0",
        "derived_from": [
            { "id": "y-look", "version": "1.0.0", "name": "Y", "authors": ["B"] },
            { "id": "x-look", "version": "1.0.0", "name": "X", "authors": ["A"] }
        ]
    });
    parsed(&v)
}

#[test]
fn s06_a44_the_credit_view_shows_credit_and_only_web_links_are_clickable() {
    let c = share::credit(&credit_preset());
    assert_eq!(c.name, "Test One");
    assert_eq!(c.description.as_deref(), Some("A description"));
    assert_eq!(c.license.as_deref(), Some("CC-BY-4.0"));
    assert_eq!(c.verified, "Not verified");
    assert_eq!(c.lineage.join(", "), "Based on Y by B, based on X by A");
    let names: Vec<_> = c.authors.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bob"]);
    assert_eq!(c.authors[0].role.as_deref(), Some("Colourist"));
    assert!(c.authors[1].links.is_empty());
    let flag = |label: &str| {
        c.authors[0]
            .links
            .iter()
            .find(|l| l.label == label)
            .map(|l| l.clickable)
    };
    assert_eq!(flag("web"), Some(true));
    assert_eq!(flag("js"), Some(false));
    assert_eq!(flag("file"), Some(false));
    // A link with no value (null) is not listed.
    assert_eq!(flag("none"), None);
    // Only a clickable link reaches the opener, once; the index and the flag are checked.
    let at = |label: &str| {
        c.authors[0]
            .links
            .iter()
            .position(|l| l.label == label)
            .unwrap()
    };
    let mut opened = Vec::new();
    share::open_link(&c, 0, at("web"), |u| opened.push(u.to_string())).unwrap();
    assert_eq!(opened, ["https://example.org"]);
    let mut never = false;
    for (a, l) in [(0, at("js")), (0, at("file")), (0, 99), (5, 0), (1, 0)] {
        let e = share::open_link(&c, a, l, |_| never = true).unwrap_err();
        assert_eq!(e.code(), "E_ARG", "{a} {l}");
    }
    // A credit built by the caller with a wrong flag is checked again.
    let mut forged = c.clone();
    let js = at("js");
    forged.authors[0].links[js].clickable = true;
    assert_eq!(
        share::open_link(&forged, 0, js, |_| never = true)
            .unwrap_err()
            .code(),
        "E_ARG"
    );
    assert!(!never);
}

fn first_trademark_word() -> String {
    std::fs::read_to_string(presets::presets_dir().join("trademark-words.txt"))
        .unwrap()
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .unwrap()
        .to_string()
}

#[test]
fn s06_a45_an_imported_name_with_a_trademark_word_installs_a_built_in_with_it_fails() {
    let env = Env::new("s06-a45");
    let lib = env.lib();
    let word = first_trademark_word();
    let mut v = base("t-mark");
    v["name"] = json!(format!("My {word} Look"));
    let p = parsed(&v);
    let imported = share::from_file(&share::to_file(&p, None).unwrap()).unwrap();
    assert!(matches!(
        preset::install(&lib, imported.preset, None).unwrap(),
        InstallOutcome::Installed { .. }
    ));
    // The same name in a built-in folder fails `presets validate`; another name passes.
    let dir = env.root.join("builtin");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        presets::presets_dir().join("trademark-words.txt"),
        dir.join("trademark-words.txt"),
    )
    .unwrap();
    let builtin = |id: &str, name: &str| {
        let mut b = base(id);
        b["name"] = json!(name);
        b["attribution"] = json!({
            "authors": [{ "name": "Tester" }], "license": "CC0-1.0", "verified": true
        });
        let f = dir.join(format!("{id}.json"));
        std::fs::write(&f, b.to_string()).unwrap();
        f
    };
    let bad = builtin("t-mark", &format!("My {word} Look"));
    let good = builtin("t-fine", "My Fine Look");
    let report = presets::validate(std::slice::from_ref(&dir));
    assert!(!report[&bad.display().to_string()].is_empty(), "{report:?}");
    assert!(report[&good.display().to_string()].is_empty(), "{report:?}");
}

#[test]
fn s06_a63_a_long_licence_is_invalid_and_an_imported_verified_flag_does_not_stand() {
    let mut v = base("t-lic");
    v["attribution"]["license"] = json!("x".repeat(65));
    assert_eq!(code_of(preset::parse(&v.to_string())), "E_PRESET_INVALID");
    let env = Env::new("s06-a63");
    let lib = env.lib();
    v["attribution"]["license"] = json!("My own terms");
    v["attribution"]["verified"] = json!(true);
    let imported = share::from_code(&make_code(v.to_string().as_bytes())).unwrap();
    assert!(!imported.attribution.verified);
    assert!(matches!(
        preset::install(&lib, imported.clone(), None).unwrap(),
        InstallOutcome::Installed { .. }
    ));
    assert_eq!(share::credit(&imported).verified, "Not verified");
    // A built-in preset is verified.
    let builtin = presets::find("true-natural").unwrap().preset;
    assert_eq!(share::credit(&builtin).verified, "Verified by rawflow");
}

#[test]
fn s06_a77_only_http_and_https_links_are_clickable() {
    let mut v = base("t-links");
    v["attribution"]["authors"][0]["links"] = json!({
        "l0": "HTTPS://example.org", "l1": " https://example.org", "l2": "ftp://x",
        "l3": "javascript:alert(1)", "l4": "https:", "l5": "http://a.example/x?y=1#z",
        "l6": "https://", "l7": "https://user@host:8080/p"
    });
    let c = share::credit(&parsed(&v));
    let got: Vec<_> = c.authors[0].links.iter().map(|l| l.clickable).collect();
    assert_eq!(got, [true, false, false, false, false, true, false, true]);
}

// ======================================================================
// S06-A61, A67, A70
// ======================================================================

#[test]
fn s06_a61_pk_is_a_zip_anything_else_json_and_limits_hold() {
    let p = simple("t-json", 3.0);
    let json = share::to_file(&p, None).unwrap();
    assert!(share::from_file(&json).is_ok());
    assert!(share::from_file(&good_zip()).is_ok());
    // A `.cube` that is small compressed and 5 MiB + 1 byte inflated.
    let mut es = good_entries("t-lut.cube", "t-lut.cube");
    es[1] = Ze::deflated("t-lut.cube", &vec![b'0'; 5 * MIB + 1]);
    assert!(es[1].stored.len() < 100_000);
    assert_eq!(code_of(share::from_file(&zip(&es))), "E_SHARE_ARCHIVE");
    // A JSON file of 64 KiB + 1 byte.
    let mut big = b"{".to_vec();
    big.resize(64 * 1024 + 1, b' ');
    assert_eq!(code_of(share::from_file(&big)), "E_SHARE_TOO_LARGE");
}

#[test]
fn s06_a67_each_broken_zip_is_an_archive_error() {
    let ok = good_entries("t-lut.cube", "t-lut.cube");
    share::from_file(&zip(&ok)).unwrap();
    let archive = |bytes: Vec<u8>, what: &str| {
        assert_eq!(
            code_of(share::from_file(&bytes)),
            "E_SHARE_ARCHIVE",
            "{what}"
        );
    };
    // preset.json twice
    let mut dup = ok.clone();
    dup[1] = dup[0].clone();
    archive(zip(&dup), "duplicate");
    // the encryption flag
    let mut enc = ok.clone();
    enc[1].flags = 1;
    archive(zip(&enc), "encrypted");
    // a zip64 end record and locator between the directory and the end record
    let mut gap = 0x0606_4b50u32.to_le_bytes().to_vec();
    gap.extend_from_slice(&[0; 52]);
    gap.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
    gap.extend_from_slice(&[0; 16]);
    archive(zip_with(&ok, &gap), "zip64 end record");
    // a zip64 extra field and a size of 0xFFFFFFFF
    let mut extra = ok.clone();
    extra[1].extra = [1u16.to_le_bytes(), 0u16.to_le_bytes()].concat();
    archive(zip(&extra), "zip64 extra field");
    let mut max = ok.clone();
    max[1].size = u32::MAX;
    archive(zip(&max), "size 0xFFFFFFFF");
    // method 12
    let mut m12 = ok.clone();
    m12[1].method = 12;
    archive(zip(&m12), "method 12");
    // a local header whose size or name differs
    let mut size = ok.clone();
    size[1].local_size = Some(5);
    archive(zip(&size), "local size");
    let mut name = ok.clone();
    name[1].local_name = "other.cube".to_string();
    archive(zip(&name), "local name");
    // a name with a backslash
    let back = good_entries("a\\x.cube", "a\\x.cube");
    archive(zip(&back), "backslash");
    // a stored zip of 8 MiB + 1 byte
    archive(padded_zip(8 * MIB + 1), "8 MiB + 1");
    // a preset.json that inflates to 64 KiB + 1 byte, and one that says 100 and holds more
    let mut json = ok.clone();
    json[0] = Ze::deflated("preset.json", &vec![b' '; 64 * 1024 + 1]);
    archive(zip(&json), "64 KiB + 1");
    let mut lie = ok.clone();
    lie[0] = Ze::deflated("preset.json", &vec![b' '; 64 * 1024 + 1]);
    lie[0].size = 100;
    archive(zip(&lie), "a size that is a lie");
    // damaged bytes: the CRC no longer matches
    let mut crc = ok;
    crc[1].crc ^= 1;
    archive(zip(&crc), "crc");
}

#[test]
fn s06_a70_sharing_writes_the_plain_form() {
    let mut v = base("t-plain");
    v["attribution"]["verified"] = json!(true);
    v["attribution"]["verified_by"] = json!("V");
    let p = preset::parse_builtin(&v.to_string()).unwrap();
    assert!(p.attribution.verified);
    let back = share::from_code(&share::to_code(&p).unwrap()).unwrap();
    assert!(!back.attribution.verified);
    assert_eq!(back.attribution.verified_by, None);
    let back = share::from_file(&share::to_file(&p, None).unwrap())
        .unwrap()
        .preset;
    assert!(!back.attribution.verified);
    assert_eq!(back.attribution.verified_by, None);
    // With a LUT: `lut.file` is `<id>.cube`.
    let mut w = lut_value("t-plain", "luts/x.cube");
    w["attribution"]["verified"] = json!(true);
    w["attribution"]["verified_by"] = json!("V");
    let q = preset::parse_builtin(&w.to_string()).unwrap();
    let back = share::from_file(&share::to_file(&q, Some(&cube())).unwrap()).unwrap();
    assert!(!back.preset.attribution.verified);
    assert_eq!(back.preset.attribution.verified_by, None);
    assert_eq!(back.preset.lut.unwrap().file, "t-plain.cube");
}

// ======================================================================
// S09-A37: import_path and export_path
// ======================================================================

fn photo(env: &Env, lib: &Library) -> PathBuf {
    let dir = env.root.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p1.jpg");
    image::RgbImage::from_fn(8, 8, |x, y| image::Rgb([x as u8 * 9, y as u8 * 7, 31]))
        .save_with_format(&path, image::ImageFormat::Jpeg)
        .unwrap();
    lib.add_folder(&dir).unwrap();
    let hash = lib.ensure_hashed(&path).unwrap();
    lib.state(&hash).unwrap().paths.remove(0)
}

#[test]
fn s09_a37_import_path_reads_a_file_and_a_qr_and_installs_nothing() {
    let env = Env::new("s09-a37-import");
    let dir = env.root.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    let p = simple("t-path", 12.0);
    std::fs::write(
        dir.join("a.rawflowpreset"),
        share::to_file(&p, None).unwrap(),
    )
    .unwrap();
    let qr = png_of(&qr_image(&share::to_code(&p).unwrap(), 768));
    std::fs::write(dir.join("b.png"), qr).unwrap();
    std::fs::write(
        dir.join("c.rawflowpreset"),
        share::to_file(&lut_preset("t-lut"), Some(&cube())).unwrap(),
    )
    .unwrap();
    let a = share::import_path(dir.join("a.rawflowpreset")).unwrap();
    assert!(same(&a.preset, &p) && a.lut.is_none());
    let b = share::import_path(dir.join("b.png")).unwrap();
    assert!(same(&b.preset, &p) && b.lut.is_none());
    let c = share::import_path(dir.join("c.rawflowpreset")).unwrap();
    assert_eq!(c.lut, Some(cube()));
    assert!(!env.user().exists(), "nothing installed");
    let e = share::import_path(dir.join("missing.rawflowpreset")).unwrap_err();
    assert_eq!(e.code(), "E_PRESET_IO");
}

#[test]
fn s09_a37_export_path_writes_new_refuses_existing_and_protects_originals() {
    let env = Env::new("s09-a37-export");
    let lib = env.lib();
    let original = photo(&env, &lib);
    let original_bytes = std::fs::read(&original).unwrap();
    let p = simple("exp-one", 7.0);
    preset::install(&lib, p.clone(), None).unwrap();
    let out = env.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let target = out.join("a.rawflowpreset");
    let why = |e: PresetError| {
        assert_eq!(e.code(), "E_PRESET_IO");
        e.detail()["why"].as_str().unwrap_or_default().to_string()
    };
    // new
    share::export_path(&lib, "exp-one", &target, ExportKind::File, false).unwrap();
    let back = share::import_path(&target).unwrap();
    assert!(same(&back.preset, &p));
    // exists
    let first = std::fs::read(&target).unwrap();
    let e = share::export_path(&lib, "exp-one", &target, ExportKind::File, false).unwrap_err();
    assert_eq!(why(e), "exists");
    assert_eq!(std::fs::read(&target).unwrap(), first);
    // overwrite of an ordinary file
    std::fs::write(&target, b"old").unwrap();
    share::export_path(&lib, "exp-one", &target, ExportKind::File, true).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), first);
    assert!(std::fs::read_dir(&out)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
    // protected: a known original, and a file inside the data dir
    let e = share::export_path(&lib, "exp-one", &original, ExportKind::File, true).unwrap_err();
    assert_eq!(why(e), "protected");
    assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
    let e = share::export_path(&lib, "exp-one", &original, ExportKind::File, false).unwrap_err();
    assert_eq!(why(e), "exists");
    let inside = env.root.join("data/presets/exp-one.json");
    let stored = std::fs::read(&inside).unwrap();
    let e = share::export_path(&lib, "exp-one", &inside, ExportKind::File, true).unwrap_err();
    assert_eq!(why(e), "protected");
    assert_eq!(std::fs::read(&inside).unwrap(), stored);
    // the message of each
    let exists = PresetError::Io {
        cause: String::new(),
        why: Some("exists".into()),
    };
    assert_eq!(exists.to_string(), "A file with this name already exists.");
    // a QR PNG, and a built-in file
    let png = out.join("a.png");
    share::export_path(&lib, "exp-one", &png, ExportKind::QrPng { px: 512 }, false).unwrap();
    assert!(same(&share::import_path(&png).unwrap().preset, &p));
    let builtin = out.join("tn.rawflowpreset");
    share::export_path(&lib, "true-natural", &builtin, ExportKind::File, false).unwrap();
    assert_eq!(
        share::import_path(&builtin).unwrap().preset.id,
        "true-natural"
    );
    // unknown id, a LUT preset as a QR, a bad id
    let e = share::export_path(
        &lib,
        "nope",
        out.join("n.rawflowpreset"),
        ExportKind::File,
        false,
    )
    .unwrap_err();
    assert_eq!(e.code(), "E_PRESET_UNKNOWN");
    let e = share::export_path(
        &lib,
        "../x",
        out.join("n.rawflowpreset"),
        ExportKind::File,
        false,
    )
    .unwrap_err();
    assert_eq!(e.code(), "E_PRESET_UNKNOWN");
    let lut_id = presets::list().into_iter().find(|e| e.has_lut).unwrap().id;
    let lut_id = lut_id.split('@').next().unwrap().to_string();
    let e = share::export_path(
        &lib,
        &lut_id,
        out.join("l.png"),
        ExportKind::QrPng { px: 512 },
        false,
    )
    .unwrap_err();
    assert_eq!(e.code(), "E_SHARE_LUT");
    assert!(!out.join("l.png").exists());
    // a built-in with a LUT as a file reads back with its LUT
    let lf = out.join("l.rawflowpreset");
    share::export_path(&lib, &lut_id, &lf, ExportKind::File, false).unwrap();
    let got = share::import_path(&lf).unwrap();
    assert!(got.lut.is_some());
    // a target whose folder is missing
    let e = share::export_path(
        &lib,
        "exp-one",
        out.join("no/dir/a.rawflowpreset"),
        ExportKind::File,
        false,
    )
    .unwrap_err();
    assert_eq!(e.code(), "E_PRESET_IO");
}

#[test]
fn s06_a67_accepted_zip_variants_read_and_a_lying_descriptor_does_not() {
    let ok = good_entries("t-lut.cube", "t-lut.cube");
    // a stored `.cube` and a deflated `preset.json`
    assert_eq!(ok[0].method, 8);
    assert_eq!(ok[1].method, 0);
    share::from_file(&zip(&ok)).unwrap();
    // flag bit 3 with zero local sizes
    let mut desc = ok.clone();
    desc[1].descriptor = true;
    desc[0].descriptor = true;
    assert_eq!(
        share::from_file(&zip(&desc)).unwrap().lut,
        Some(cube()),
        "data descriptor"
    );
    // flag bit 3 with wrong non-zero local sizes
    desc[1].local_size = Some(5);
    assert_eq!(code_of(share::from_file(&zip(&desc))), "E_SHARE_ARCHIVE");
    // an end record with a trailing comment
    let commented = zip_full(&ok, 0, &[], b"made elsewhere");
    assert!(share::from_file(&commented).is_ok());
    // a comment that does not run to the end of the file
    let mut junk = commented;
    junk.push(0);
    assert_eq!(code_of(share::from_file(&junk)), "E_SHARE_ARCHIVE");
}

#[test]
fn s09_a37_export_path_protects_every_target_and_a_failed_write_leaves_nothing() {
    let env = Env::new("s09-a37-protect");
    let lib = env.lib();
    let original = photo(&env, &lib);
    let original_bytes = std::fs::read(&original).unwrap();
    preset::install(&lib, simple("exp-two", 9.0), None).unwrap();
    let out = env.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let why = |e: PresetError| {
        assert_eq!(e.code(), "E_PRESET_IO");
        e.detail()["why"].as_str().unwrap_or_default().to_string()
    };
    // a new file inside the data dir, with and without `overwrite`
    let inside = env.root.join("data/new.rawflowpreset");
    for overwrite in [false, true] {
        let e =
            share::export_path(&lib, "exp-two", &inside, ExportKind::File, overwrite).unwrap_err();
        assert_eq!(why(e), "protected");
        assert!(!inside.exists());
    }
    // a symlink to an original
    let link = out.join("link.rawflowpreset");
    std::os::unix::fs::symlink(&original, &link).unwrap();
    let e = share::export_path(&lib, "exp-two", &link, ExportKind::File, true).unwrap_err();
    assert_eq!(why(e), "protected");
    let e = share::export_path(&lib, "exp-two", &link, ExportKind::File, false).unwrap_err();
    assert_eq!(why(e), "exists");
    assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    // a failed write: the target is a folder with a file in it
    let dir = out.join("folder");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("keep"), b"keep").unwrap();
    let e = share::export_path(&lib, "exp-two", &dir, ExportKind::File, true).unwrap_err();
    assert_eq!(e.code(), "E_PRESET_IO");
    assert_eq!(why(e), "");
    assert_eq!(std::fs::read(dir.join("keep")).unwrap(), b"keep");
    // a missing folder
    let e =
        share::export_path(&lib, "exp-two", out.join("no/x"), ExportKind::File, false).unwrap_err();
    assert_eq!(e.code(), "E_PRESET_IO");
    let tmp: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(tmp.is_empty(), "{tmp:?}");
    // a plain write without `overwrite` leaves only the target
    let fresh = out.join("fresh.rawflowpreset");
    share::export_path(&lib, "exp-two", &fresh, ExportKind::File, false).unwrap();
    let names: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    // import of a folder is refused
    assert_eq!(share::import_path(&dir).unwrap_err().code(), "E_PRESET_IO");
}

// ======================================================================
// Phase 5 exit (plan entry 118)
// ======================================================================

/// The golden chart of `golden.rs` (256×128, linear).
fn golden_chart() -> (Vec<[f32; 3]>, usize, usize) {
    let (w, h) = (256usize, 128usize);
    let hsv = |h: f32, s: f32, v: f32| -> [f32; 3] {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let (r, g, b) = match (h / 60.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        [r + v - c, g + v - c, b + v - c]
    };
    let mut px = vec![[0.0; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            px[y * w + x] = match y {
                0..=31 => [0.18 * (t * 10.0 - 6.0).exp2(); 3],
                32..=63 => hsv((x / 16) as f32 * 22.5, 0.35, 0.3),
                64..=95 => hsv((x / 16) as f32 * 22.5, 0.85, 0.3),
                96..=111 => hsv(
                    20.0 + (x / 32) as f32 * 3.0,
                    0.3 + (x / 32) as f32 * 0.05,
                    0.12 + (x / 32) as f32 * 0.06,
                ),
                _ => hsv((x / 32) as f32 * 45.0, 0.2, 1.2 + t * 1.8),
            };
        }
    }
    (px, w, h)
}

fn golden_bytes(doc: &EditDoc) -> Vec<u8> {
    let (look, _) = edit::to_v1(doc).unwrap();
    let p = edit::resolve(&look.preset, doc);
    let (mut px, w, h) = golden_chart();
    quantize8(&develop(
        &mut px,
        w,
        h,
        0.0,
        &p,
        look.lut.as_ref(),
        42,
        None,
        1.0,
    ))
    .into_raw()
}

#[test]
fn phase5_exit_code_roundtrip_same_render() {
    set_exact_math(true);
    // A user preset with a curve, HSL and a split tone.
    let mut v = base("exit-look");
    v["look"] = json!({ "ops": [
        { "basic": {
            "exposure_ev": 0.3, "contrast": 25, "saturation": -10, "vibrance": 20,
            "hsl": { "orange": { "h": 5, "s": 15, "l": -10 }, "blue": { "h": -8, "s": 12, "l": 6 } },
            "split_tone": { "shadow_hue": 220, "shadow_sat": 20, "highlight_hue": 40,
                            "highlight_sat": 15, "balance": 10 } } },
        { "curve": { "luma": [[0, 0.02], [0.3, 0.25], [0.7, 0.8], [1, 1]] } }
    ] });
    let p = parsed(&v);
    let doc = EditDoc {
        preset: Some(p.key()),
        strength: Some(1.0),
        ..Default::default()
    };
    let (code, first) = {
        let env = Env::new("phase5-exit-a");
        let lib = env.lib();
        preset::install(&lib, p.clone(), None).unwrap();
        let first = golden_bytes(&doc);
        // The look does something: the chart differs from the same chart with no preset.
        assert_ne!(first, golden_bytes(&EditDoc::default()));
        (share::to_code(&p).unwrap(), first)
    };
    // A second, empty data dir: the code is read, installed, and renders the same.
    let env = Env::new("phase5-exit-b");
    assert!(!env.user().exists());
    let lib = env.lib();
    let got = share::from_code(&code).unwrap();
    let id = match preset::install(&lib, got, None).unwrap() {
        InstallOutcome::Installed { id } => id,
        other => panic!("{other:?}"),
    };
    assert_eq!(id, "exit-look");
    let second = golden_bytes(&doc);
    assert_eq!(blake3::hash(&first), blake3::hash(&second));
}
