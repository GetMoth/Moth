//! What a downloaded or user-picked file must look like to be stored as cover art: a JPEG, PNG or
//! WebP by its first bytes, under the size cap, with a width and height read from its header that a
//! cover could plausibly have. Plain bytes in, a verdict out; nothing here decodes pixels.

use crate::i18n::{tr, Lang};

/// No cover is larger than this; a bigger body is refused before it is stored.
pub const MAX_ART_BYTES: usize = 4 * 1024 * 1024;
/// A picture chosen by the person may be larger than anything a store serves.
pub const MAX_PICKED_BYTES: usize = 8 * 1024 * 1024;
/// Smaller than this is an error page or a tracking pixel, not a cover.
pub const MIN_ART_BYTES: usize = 512;
const MIN_SIDE: u32 = 64;
const MAX_SIDE: u32 = 8000;
const MAX_ASPECT: u32 = 5;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// The extension the bytes really have (from magic bytes only), whatever the file was called.
pub fn sniff_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(&PNG_SIGNATURE) {
        Some("png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
}

impl Probe {
    pub fn is_wide(&self) -> bool {
        self.width > self.height
    }
}

/// Why a picture was refused, in words the person can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotAPicture,
    TooLarge,
    TooSmall,
    /// Within the byte cap, but more pixels on a side than a cover needs.
    TooManyPixels,
    OddShape,
}

impl Refusal {
    pub fn sentence(self, lang: Lang) -> String {
        tr(lang, match self {
            Refusal::NotAPicture => "That file isn't a PNG, JPEG or WebP picture.",
            Refusal::TooLarge => "That picture is too large. Pick one under 8 MB.",
            Refusal::TooSmall => "That picture is too small to be a cover.",
            Refusal::TooManyPixels => "That picture has more pixels than a cover needs. Pick one no more than 8000 pixels on its longest side.",
            Refusal::OddShape => "That picture is too narrow or too wide to be a cover.",
        })
    }
}

/// Checks magic bytes, size and header dimensions against `max_bytes`.
pub fn check(bytes: &[u8], max_bytes: usize) -> Result<Probe, Refusal> {
    let ext = sniff_extension(bytes).ok_or(Refusal::NotAPicture)?;
    if bytes.len() > max_bytes {
        return Err(Refusal::TooLarge);
    }
    if bytes.len() < MIN_ART_BYTES {
        return Err(Refusal::TooSmall);
    }
    let (width, height) = dimensions(bytes, ext).ok_or(Refusal::NotAPicture)?;
    sane_shape(width, height)?;
    Ok(Probe { ext, width, height })
}

fn sane_shape(width: u32, height: u32) -> Result<(), Refusal> {
    if width < MIN_SIDE || height < MIN_SIDE {
        return Err(Refusal::TooSmall);
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(Refusal::TooManyPixels);
    }
    if width > height * MAX_ASPECT || height > width * MAX_ASPECT {
        return Err(Refusal::OddShape);
    }
    Ok(())
}

/// A downloaded picture that passed: its real extension, and whether it is wider than tall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    pub ext: &'static str,
    pub wide: bool,
}

/// For automatic downloads: magic bytes and size always; the shape too when the header gives one
/// (an unusual header that has no readable size is kept as a tall cover, since a store served it).
pub fn accept_download(bytes: &[u8]) -> Option<Download> {
    let ext = sniff_extension(bytes)?;
    if bytes.len() < MIN_ART_BYTES || bytes.len() > MAX_ART_BYTES {
        return None;
    }
    match dimensions(bytes, ext) {
        Some((w, h)) => sane_shape(w, h).ok().map(|()| Download { ext, wide: w > h }),
        None => Some(Download { ext, wide: false }),
    }
}

fn dimensions(bytes: &[u8], ext: &str) -> Option<(u32, u32)> {
    match ext {
        "png" => png_dimensions(bytes),
        "jpg" => jpeg_dimensions(bytes),
        _ => webp_dimensions(bytes),
    }
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn png_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 24 || &b[12..16] != b"IHDR" {
        return None;
    }
    Some((be32(&b[16..20]), be32(&b[20..24])))
}

fn is_start_of_frame(marker: u8) -> bool {
    matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
}

fn jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    for _ in 0..512 {
        while *b.get(i)? == 0xff && *b.get(i + 1)? == 0xff {
            i += 1;
        }
        if *b.get(i)? != 0xff {
            return None;
        }
        let marker = *b.get(i + 1)?;
        if marker == 0xda || marker == 0xd9 {
            return None;
        }
        if matches!(marker, 0x01 | 0xd0..=0xd8) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        if is_start_of_frame(marker) {
            let h = u16::from_be_bytes([*b.get(i + 5)?, *b.get(i + 6)?]);
            let w = u16::from_be_bytes([*b.get(i + 7)?, *b.get(i + 8)?]);
            return Some((u32::from(w), u32::from(h)));
        }
        i += 2 + len.max(2);
    }
    None
}

fn le24(b: &[u8]) -> u32 {
    u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16
}

fn webp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8X" if b.len() >= 30 => Some((le24(&b[24..27]) + 1, le24(&b[27..30]) + 1)),
        b"VP8 " if b.len() >= 30 && b[23..26] == [0x9d, 0x01, 0x2a] => {
            Some((u32::from(u16::from_le_bytes([b[26], b[27]]) & 0x3fff), u32::from(u16::from_le_bytes([b[28], b[29]]) & 0x3fff)))
        }
        b"VP8L" if b.len() >= 25 && b[20] == 0x2f => {
            let bits = u32::from_le_bytes([b[21], b[22], b[23], b[24]]);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        _ => None,
    }
}

/// Builders for headers that carry real dimensions, shared by tests in this crate and in src-tauri.
#[cfg(any(test, feature = "ts"))]
pub mod samples {
    use super::PNG_SIGNATURE;

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = PNG_SIGNATURE.to_vec();
        b.extend([0, 0, 0, 13]);
        b.extend(b"IHDR");
        b.extend(width.to_be_bytes());
        b.extend(height.to_be_bytes());
        b.resize(2048, 7);
        b
    }

    pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8];
        b.extend(height.to_be_bytes());
        b.extend(width.to_be_bytes());
        b.extend([1, 1, 0x11, 0]);
        b.resize(2048, 7);
        b
    }

    pub fn webp_lossless(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0".to_vec();
        b.push(0x2f);
        b.extend(((width - 1) | ((height - 1) << 14)).to_le_bytes());
        b.resize(2048, 7);
        b
    }

    pub fn webp_extended(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        b.extend(&(width - 1).to_le_bytes()[..3]);
        b.extend(&(height - 1).to_le_bytes()[..3]);
        b.resize(2048, 7);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;

    #[test]
    fn each_format_reports_its_extension_and_real_dimensions() {
        assert_eq!(check(&png(600, 900), MAX_ART_BYTES), Ok(Probe { ext: "png", width: 600, height: 900 }));
        assert_eq!(check(&jpeg(600, 900), MAX_ART_BYTES), Ok(Probe { ext: "jpg", width: 600, height: 900 }));
        assert_eq!(check(&webp_lossless(600, 900), MAX_ART_BYTES), Ok(Probe { ext: "webp", width: 600, height: 900 }));
        assert_eq!(check(&webp_extended(460, 215), MAX_ART_BYTES).map(|p| (p.width, p.height, p.is_wide())), Ok((460, 215, true)));
    }

    #[test]
    fn odd_content_is_refused_with_a_reason() {
        assert_eq!(check(b"<html>captive portal</html>", MAX_ART_BYTES), Err(Refusal::NotAPicture));
        let mut gif = b"GIF89a".to_vec();
        gif.resize(2048, 0);
        assert_eq!(check(&gif, MAX_ART_BYTES), Err(Refusal::NotAPicture));
        assert_eq!(check(&png(600, 900)[..100], MAX_ART_BYTES), Err(Refusal::TooSmall));
        assert_eq!(check(&png(10, 10), MAX_ART_BYTES), Err(Refusal::TooSmall));
        assert_eq!(check(&png(9000, 600), MAX_ART_BYTES), Err(Refusal::TooManyPixels));
        assert_eq!(check(&png(600, 9000), MAX_ART_BYTES), Err(Refusal::TooManyPixels));
        assert!(!Refusal::TooManyPixels.sentence(Lang::English).contains("too small"));
        assert_eq!(accept_download(&png(9000, 6000)), None);
        assert_eq!(check(&png(3000, 100), MAX_ART_BYTES), Err(Refusal::OddShape));
        let mut truncated = vec![0xff, 0xd8, 0xff, 0xe0];
        truncated.resize(2048, 7);
        assert_eq!(check(&truncated, MAX_ART_BYTES), Err(Refusal::NotAPicture), "a JPEG with no frame header has no size");
        let mut huge = png(600, 900);
        huge.resize(MAX_ART_BYTES + 1, 0);
        assert_eq!(check(&huge, MAX_ART_BYTES), Err(Refusal::TooLarge));
        assert!(check(&huge, MAX_PICKED_BYTES).is_ok());
        assert_eq!(accept_download(&huge), None);
    }

    #[test]
    fn a_download_is_judged_by_shape_when_the_header_has_one() {
        assert_eq!(accept_download(&jpeg(600, 900)), Some(Download { ext: "jpg", wide: false }));
        assert_eq!(accept_download(&png(460, 215)), Some(Download { ext: "png", wide: true }));
        assert_eq!(accept_download(&png(10, 10)), None);
        assert_eq!(accept_download(&png(3000, 100)), None);
        let mut odd_header = vec![0xff, 0xd8, 0xff, 0xe0];
        odd_header.resize(2048, 7);
        assert_eq!(accept_download(&odd_header), Some(Download { ext: "jpg", wide: false }));
        assert_eq!(accept_download(b"<html>"), None);
    }

    #[test]
    fn a_header_that_lies_about_its_length_does_not_panic() {
        for cut in 0..40 {
            let _ = check(&jpeg(600, 900)[..cut.min(2048)], 10);
            let _ = webp_dimensions(&webp_lossless(10, 10)[..cut]);
            let _ = png_dimensions(&png(10, 10)[..cut]);
        }
        let mut loop_forever = vec![0xff, 0xd8];
        for _ in 0..2000 {
            loop_forever.extend([0xff, 0xe0, 0, 2]);
        }
        assert_eq!(jpeg_dimensions(&loop_forever), None);
    }
}
