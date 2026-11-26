// SPDX-License-Identifier: GPL-3.0-or-later
//! Copy EXIF into exported JPEGs (SPEC §5a #3: EXIF and GPS kept).
//! Source: the camera's paired `DSC….JPG` in the cache, whose APP1 block holds the full Sony EXIF.
//! Orientation is patched to 1 because rawflow rotates the pixels itself.
//! ponytail: photos shot RAW-only get no EXIF yet; writing EXIF from the ARW's own IFDs comes
//! when someone shoots without JPEG pairs.

use std::path::Path;

/// `jpeg` with the paired camera JPG's EXIF inserted after SOI, or None if there is none.
pub fn with_exif(jpeg: &[u8], arw: &Path, w: u32, h: u32) -> Option<Vec<u8>> {
    let pair = ["JPG", "jpg"]
        .iter()
        .map(|e| arw.with_extension(e))
        .find(|p| p.exists())?;
    let cam = std::fs::read(pair).ok()?;
    let mut app1 = find_exif_segment(&cam)?.to_vec();
    patch_tiff(&mut app1[10..], w, h);
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut out = Vec::with_capacity(jpeg.len() + app1.len());
    out.extend_from_slice(&jpeg[..2]);
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    Some(out)
}

/// The whole APP1 "Exif\0\0" segment (marker + length + payload).
fn find_exif_segment(j: &[u8]) -> Option<&[u8]> {
    let mut i = 2;
    while i + 4 <= j.len() && j[i] == 0xFF {
        let marker = j[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            return None; // start of scan: no more metadata segments
        }
        let len = u16::from_be_bytes([j[i + 2], j[i + 3]]) as usize;
        let seg = j.get(i..i + 2 + len)?;
        if marker == 0xE1 && seg.get(4..10) == Some(b"Exif\0\0") {
            return Some(seg);
        }
        i += 2 + len;
    }
    None
}

/// Make the camera's EXIF true for our output, in place:
/// Orientation (IFD0 0x0112) = 1 because we rotate pixels; PixelX/YDimension (Exif IFD
/// 0xA002/0xA003) = the exported size; IFD1 (the camera's own, unrotated thumbnail) dropped by
/// zeroing IFD0's next-IFD offset.
fn patch_tiff(t: &mut [u8], w: u32, h: u32) {
    let le = match t.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return,
    };
    let rd = |b: &[u8], o: usize, n: usize| -> Option<u32> {
        let s = b.get(o..o + n)?;
        let mut v = 0u32;
        for i in 0..n {
            let byte = if le { s[n - 1 - i] } else { s[i] } as u32;
            v = (v << 8) | byte;
        }
        Some(v)
    };
    let wr = |b: &mut [u8], o: usize, n: usize, v: u32| {
        if let Some(s) = b.get_mut(o..o + n) {
            for i in 0..n {
                let byte = (v >> (8 * i)) as u8;
                s[if le { i } else { n - 1 - i }] = byte;
            }
        }
    };
    let Some(ifd0) = rd(t, 4, 4).map(|v| v as usize) else {
        return;
    };
    let Some(n) = rd(t, ifd0, 2).map(|v| v as usize) else {
        return;
    };
    let mut exif_ifd = None;
    for k in 0..n {
        let e = ifd0 + 2 + k * 12;
        match rd(t, e, 2) {
            Some(0x0112) => wr(t, e + 8, 2, 1),
            Some(0x8769) => exif_ifd = rd(t, e + 8, 4).map(|v| v as usize),
            _ => {}
        }
    }
    wr(t, ifd0 + 2 + n * 12, 4, 0); // drop IFD1 (thumbnail)
    if let Some(ex) = exif_ifd {
        let m = rd(t, ex, 2).unwrap_or(0) as usize;
        for k in 0..m {
            let e = ex + 2 + k * 12;
            let size = match rd(t, e, 2) {
                Some(0xA002) => w,
                Some(0xA003) => h,
                _ => continue,
            };
            match rd(t, e + 2, 2) {
                Some(3) => wr(t, e + 8, 2, size.min(65535)),
                Some(4) => wr(t, e + 8, 4, size),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal big-endian TIFF with one IFD0 entry: Orientation = 6.
    fn app1() -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
        tiff.extend_from_slice(&[
            0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        let mut seg = vec![0xFF, 0xE1];
        seg.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
        seg.extend_from_slice(b"Exif\0\0");
        seg.extend_from_slice(&tiff);
        seg
    }

    #[test]
    fn copies_exif_and_resets_orientation() {
        let dir = std::env::temp_dir().join(format!("rawflow-exif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cam = vec![0xFF, 0xD8];
        cam.extend(app1());
        cam.extend([0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
        std::fs::write(dir.join("DSC1.JPG"), &cam).unwrap();
        let ours = [0xFF, 0xD8, 0xFF, 0xD9];
        let out = with_exif(&ours, &dir.join("DSC1.ARW"), 10, 20).unwrap();
        let seg = find_exif_segment(&out).unwrap();
        assert_eq!(seg[10 + 8 + 2 + 8 + 1], 1, "orientation patched to 1");
        assert!(with_exif(&ours, &dir.join("NOPAIR.ARW"), 10, 20).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
