//! Admit a bounded static raster before the native client calls a decoder.
use std::io::{self, Read};

pub(super) const ENCODED_LIMIT: u64 = 8 * 1024 * 1024;
const SIDE_LIMIT: u32 = 4096;
const PIXEL_LIMIT: u32 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RasterFormat {
    Png,
    Jpeg,
    Bmp,
}

pub struct Raster {
    pub format: RasterFormat,
    pub width: u32,
    pub height: u32,
    pub encoded: Vec<u8>,
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as u32)
}

fn jpeg_size(mut bytes: &[u8]) -> Option<(u32, u32)> {
    bytes = bytes.strip_prefix(b"\xff\xd8")?;
    let mut size = None;
    loop {
        bytes = bytes.strip_prefix(b"\xff")?;
        while bytes.first() == Some(&0xff) {
            bytes = &bytes[1..];
        }
        let (&marker, segment) = bytes.split_first()?;
        let len = be16(segment, 0)? as usize;
        if len < 2 || len > segment.len() {
            return None;
        }
        match marker {
            0xc0..=0xc2 if size.is_none() && len >= 8 => {
                if segment[2] != 8 || !matches!(segment[7], 1 | 3 | 4) || len != 8 + usize::from(segment[7]) * 3 {
                    return None;
                }
                size = Some((be16(segment, 5)?, be16(segment, 3)?));
            }
            0xda => return size,
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return None,
        }
        bytes = &segment[len..];
    }
}

fn header(bytes: &[u8]) -> Option<(RasterFormat, u32, u32)> {
    let (format, w, h) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") && bytes.len() >= 33 {
        let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        (RasterFormat::Png, width, height)
    } else if bytes.starts_with(b"BM") && bytes.len() >= 54 {
        let version = u32::from_le_bytes(bytes[14..18].try_into().ok()?);
        if !matches!(version, 40 | 52 | 56 | 108 | 124) {
            return None;
        }
        let width = u32::from_le_bytes(bytes[18..22].try_into().ok()?);
        let height = i32::from_le_bytes(bytes[22..26].try_into().ok()?).unsigned_abs();
        (RasterFormat::Bmp, width, height)
    } else {
        let (width, height) = jpeg_size(bytes)?;
        (RasterFormat::Jpeg, width, height)
    };
    if !(1..=SIDE_LIMIT).contains(&w) || !(1..=SIDE_LIMIT).contains(&h) || w.checked_mul(h)? > PIXEL_LIMIT {
        return None;
    }
    Some((format, w, h))
}

pub(super) fn complete(prefix: &mut Vec<u8>, remaining: impl Read, bytes: u64) -> io::Result<Option<Raster>> {
    if bytes > ENCODED_LIMIT || bytes < prefix.len() as u64 {
        return Ok(None);
    }
    let Some((format, width, height)) = header(prefix) else {
        return Ok(None);
    };
    if bytes > prefix.len() as u64 {
        remaining.take(bytes - prefix.len() as u64 + 1).read_to_end(prefix)?;
        if prefix.len() as u64 != bytes {
            return Ok(None);
        }
    }
    Ok(Some(Raster {
        format,
        width,
        height,
        encoded: std::mem::take(prefix),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(w.to_be_bytes());
        bytes.extend(h.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    #[test]
    fn m5_raster_header_limits_both_dimensions_before_decode() {
        assert_eq!(header(&png(2048, 2048)), Some((RasterFormat::Png, 2048, 2048)));
        for (w, h) in [(2049, 2048), (0, 1), (1, 0), (1, u32::MAX), (4097, 1), (4096, 4096)] {
            assert_eq!(header(&png(w, h)), None);
        }
        let mut bmp = vec![0; 54];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[14] = 40;
        bmp[18] = 64;
        bmp[22..26].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(header(&bmp), Some((RasterFormat::Bmp, 64, 2)));
        bmp[22..26].copy_from_slice(&i32::MIN.to_le_bytes());
        assert!(header(&bmp).is_none());
        for invalid in [b"GIF89a".as_slice(), b"<svg/>", b"BM", b"not an image"] {
            assert!(header(invalid).is_none());
        }
    }

    #[test]
    fn m5_jpeg_requires_one_frame_with_dimensions_before_the_first_scan() {
        let mut jpeg = b"\xff\xd8\xff\xe1\0\x04xx\xff\xff\xc2\0\x0b\x08\0\x0a\0\x20\x01\x01\x11\0\xff\xda\0\x08\x01\x01\0\0\x3f\0".to_vec();
        assert_eq!(header(&jpeg), Some((RasterFormat::Jpeg, 32, 10)));
        for end in 0..jpeg.len() {
            assert_eq!(header(&jpeg[..end]), None);
        }
        let mut duplicate = jpeg.clone();
        duplicate.splice(8..8, jpeg[8..22].iter().copied());
        assert_eq!(header(&duplicate), None);
        jpeg[14] = 0x7f;
        assert_eq!(header(&jpeg), None);
        assert_eq!(header(b"\xff\xd8\xff\xe1\0\0"), None);
    }

    #[test]
    fn m5_raster_read_rejects_oversize_or_changed_input() {
        let mut initial = png(12, 24);
        let len = initial.len() as u64;
        assert!(complete(&mut initial, io::empty(), ENCODED_LIMIT + 1).unwrap().is_none());
        assert!(complete(&mut initial, io::empty(), len + 1).unwrap().is_none());
        assert!(complete(&mut initial.clone(), b"xy".as_slice(), len + 1).unwrap().is_none());
        let raster = complete(&mut initial, b"xy".as_slice(), len + 2).unwrap().unwrap();
        assert!(initial.is_empty());
        assert!(raster.encoded.ends_with(b"xy"));
        assert_eq!((raster.width, raster.height), (12, 24));
    }
}
