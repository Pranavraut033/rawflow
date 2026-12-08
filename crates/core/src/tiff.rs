// SPDX-License-Identifier: GPL-3.0-or-later
//! Just enough TIFF walking to read the few ARW tags rawler doesn't expose
//! (Sony maker-note focus point and correction flag, SubIFD lens-correction knots).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

pub struct Tiff<'a> {
    b: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    pub fn new(b: &'a [u8]) -> Option<Self> {
        let le = match b.get(0..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Self { b, le })
    }

    pub fn u16(&self, o: usize) -> Option<u16> {
        let x: [u8; 2] = self.b.get(o..o.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le {
            u16::from_le_bytes(x)
        } else {
            u16::from_be_bytes(x)
        })
    }

    pub fn u32(&self, o: usize) -> Option<u32> {
        let x: [u8; 4] = self.b.get(o..o.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le {
            u32::from_le_bytes(x)
        } else {
            u32::from_be_bytes(x)
        })
    }

    pub fn ifd0(&self) -> Option<usize> {
        self.u32(4).map(|v| v as usize)
    }

    /// `(type, count, value-or-offset field position)` of `tag` in the IFD at `ifd`.
    pub fn entry(&self, ifd: usize, tag: u16) -> Option<(u16, u32, usize)> {
        let n = self.u16(ifd)? as usize;
        (0..n.min(1000)).find_map(|i| {
            let e = ifd + 2 + i * 12;
            (self.u16(e)? == tag).then(|| Some((self.u16(e + 2)?, self.u32(e + 4)?, e + 8)))?
        })
    }

    /// Start of the Sony maker-note IFD (IFD0 → ExifIFD → MakerNote). Offsets inside it are
    /// relative to the TIFF start (the file start for ARW).
    pub fn sony_makernote(&self) -> Option<usize> {
        let exif = self.u32(self.entry(self.ifd0()?, 0x8769)?.2)? as usize;
        let mut mn = self.u32(self.entry(exif, 0x927C)?.2)? as usize;
        if self.b.get(mn..mn + 4)? == b"SONY" {
            mn += 12; // "SONY DSC \0\0\0" header on some models
        }
        Some(mn)
    }

    /// SubIFD offsets (IFD0 tag 0x014A): one inline LONG, or an array at an offset.
    pub fn sub_ifds(&self) -> Vec<usize> {
        let Some((_, count, f)) = self.ifd0().and_then(|i| self.entry(i, 0x014A)) else {
            return Vec::new();
        };
        if count == 1 {
            return self.u32(f).map(|v| vec![v as usize]).unwrap_or_default();
        }
        let Some(off) = self.u32(f) else {
            return Vec::new();
        };
        // ponytail: a hostile count would loop ~4e9 times; real files have a handful of SubIFDs.
        (0..(count as usize).min(64))
            .filter_map(|i| self.u32(off as usize + 4 * i).map(|v| v as usize))
            .collect()
    }
}
