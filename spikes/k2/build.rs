// SPDX-License-Identifier: GPL-3.0-or-later
// tauri-build/codegen needs icons/icon.png on macOS; write a 1x1 RGBA PNG if there is none (no binary tooling here).

fn crc32(d: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in d {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let body: Vec<u8> = ty.iter().chain(data).copied().collect();
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

fn main() {
    let path = std::path::Path::new("icons/icon.png");
    if !path.exists() {
        let raw = [0u8, 0x20, 0x20, 0x20, 0xFF]; // filter byte + one RGBA pixel
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        let mut z = vec![0x78, 0x01, 0x01, 5, 0, 0xFA, 0xFF];
        z.extend(raw);
        z.extend(((b << 16) | a).to_be_bytes());
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        chunk(&mut png, b"IDAT", &z);
        chunk(&mut png, b"IEND", &[]);
        std::fs::create_dir_all("icons").unwrap();
        std::fs::write(path, png).unwrap();
    }
    tauri_build::build();
}
