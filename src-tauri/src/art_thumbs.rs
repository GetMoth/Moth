//! Smaller copies of covers for the Library's tiles and rows: `art://localhost/{file}?w=240` or `?w=480`.
//!
//! The Library drew full `library_600x900` covers in tiles about 185 CSS px wide, so the webview decoded
//! about 11 times the pixels it showed; that is slow on WebKitGTK's software decode, the Deck and phones.
//! A copy is made once, on the blocking worker that answers `art://`, and kept in `art/thumbs/` under a
//! name carrying the original's length and modification time (`cover_files::thumb_stem`), so a changed
//! cover never serves an old copy. A width is a ladder step, not any number, so each cover has at most two.

use std::io::{BufReader, Cursor};
use std::path::Path;

use image::{DynamicImage, ImageFormat, ImageReader, Limits};

use crate::cover_files::{forget_thumbs_except, thumb_stamp, thumb_stem, thumbs_dir};

/// The widths a page may ask for. A tile asks for 480 (about 240 CSS px at DPR 2), a row or a small thumb 240.
pub const STEPS: [u32; 2] = [240, 480];

const MAX_SOURCE_SIDE: u32 = 8000;
const MAX_DECODE_BYTES: u64 = 320 * 1024 * 1024;
const JPEG_QUALITY: u8 = 85;

/// The ladder step for a requested width: the smallest step at least `w`; None above the top step.
pub fn step(w: u32) -> Option<u32> {
    STEPS.into_iter().find(|s| w <= *s)
}

/// The `w` query parameter, when there is one.
pub fn requested_width(query: Option<&str>) -> Option<u32> {
    query?.split('&').find_map(|pair| pair.strip_prefix("w=")?.parse().ok())
}

/// The size of the copy that still covers a 2:3 box `w` wide (what a tile or row shows, `object-fit:
/// cover`), keeping the picture's shape; None when the original is no bigger than that already.
pub fn target(width: u32, height: u32, w: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let scale = (w as f64 / width as f64).max(w as f64 * 1.5 / height as f64);
    if scale >= 1.0 {
        return None;
    }
    Some((((width as f64 * scale).ceil() as u32).max(1), ((height as f64 * scale).ceil() as u32).max(1)))
}

fn format_of(head: &[u8]) -> Option<ImageFormat> {
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageFormat::Png)
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    limits
}

fn reader(path: &Path, format: ImageFormat) -> Option<ImageReader<BufReader<std::fs::File>>> {
    let mut reader = ImageReader::with_format(BufReader::new(std::fs::File::open(path).ok()?), format);
    reader.limits(limits());
    Some(reader)
}

/// The copy's bytes and content type: a JPEG, or a PNG when the picture has transparency.
fn make(path: &Path, format: ImageFormat, w: u32) -> Option<(Vec<u8>, &'static str)> {
    let mut decoder = reader(path, format)?.into_decoder().ok()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder).ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let (tw, th) = target(picture.width(), picture.height(), w).unwrap_or((picture.width(), picture.height()));
    let small = picture.resize_exact(tw, th, image::imageops::FilterType::CatmullRom);
    let mut out = Vec::new();
    if small.color().has_alpha() {
        small.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).ok()?;
        Some((out, "image/png"))
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&small.to_rgb8()).ok()?;
        Some((out, "image/jpeg"))
    }
}

/// The copy of `name` for width `w` (already a ladder step), made and stored on first use; None means
/// serve the original (a WebP, a picture already small enough, or anything that failed).
pub fn serve(art_dir: &Path, name: &str, w: u32) -> Option<(Vec<u8>, &'static str)> {
    let path = art_dir.join(name);
    let stamp = thumb_stamp(&std::fs::metadata(&path).ok()?);
    let stem = thumb_stem(name, stamp, w);
    let dir = thumbs_dir(art_dir);
    for (ext, content_type) in [("jpg", "image/jpeg"), ("png", "image/png")] {
        if let Ok(bytes) = std::fs::read(dir.join(format!("{stem}.{ext}"))) {
            return Some((bytes, content_type));
        }
    }
    let mut head = [0u8; 8];
    std::io::Read::read_exact(&mut std::fs::File::open(&path).ok()?, &mut head).ok()?;
    let format = format_of(&head)?;
    let (width, height) = reader(&path, format)?.into_dimensions().ok()?;
    target(width, height, w)?;
    let (bytes, content_type) = make(&path, format, w)?;
    let ext = if content_type == "image/png" { "png" } else { "jpg" };
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!("{stem}.{ext}.{}.part", uuid::Uuid::new_v4().simple()));
    if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, dir.join(format!("{stem}.{ext}"))).is_ok() {
        forget_thumbs_except(art_dir, name, Some(stamp));
    } else {
        std::fs::remove_file(&tmp).ok();
    }
    Some((bytes, content_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-art-thumbs-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&picture).unwrap();
        out
    }

    fn png_with_alpha(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbaImage::from_fn(width, height, |x, _| image::Rgba([200, 100, 50, (x % 256) as u8]));
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(picture).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }

    fn size_of(bytes: &[u8]) -> (u32, u32) {
        let picture = image::load_from_memory(bytes).unwrap();
        (picture.width(), picture.height())
    }

    fn thumbs(art: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(thumbs_dir(art)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn a_width_snaps_to_the_ladder_and_reads_from_the_query() {
        assert_eq!((step(1), step(240), step(241), step(480), step(481)), (Some(240), Some(240), Some(480), Some(480), None));
        assert_eq!(requested_width(Some("v=123&w=480")), Some(480));
        assert_eq!(requested_width(Some("w=240&fit=wide")), Some(240));
        assert_eq!((requested_width(Some("v=1")), requested_width(None), requested_width(Some("w=big"))), (None, None, None));
    }

    #[test]
    fn the_copy_still_covers_a_two_by_three_box_of_that_width() {
        assert_eq!(target(600, 900, 480), Some((480, 720)));
        assert_eq!(target(600, 900, 240), Some((240, 360)));
        assert_eq!(target(600, 800, 240), Some((270, 360)), "a squatter cover keeps its shape and is tall enough");
        assert_eq!(target(920, 430, 480), None, "wide art is not tall enough to shrink for a tile");
        assert_eq!(target(460, 215, 240), None);
        assert_eq!(target(300, 450, 480), None, "a cover smaller than the box is served as it is");
        assert_eq!(target(0, 900, 240), None);
    }

    #[test]
    fn a_cover_is_shrunk_once_and_the_copy_is_served_after() {
        let art = scratch("once");
        std::fs::write(art.join("10_cover.jpg"), jpeg(600, 900)).unwrap();
        let (bytes, content_type) = serve(&art, "10_cover.jpg", 480).unwrap();
        assert_eq!((size_of(&bytes), content_type), ((480, 720), "image/jpeg"));
        let made = thumbs(&art);
        assert_eq!(made.len(), 1);
        assert!(made[0].starts_with("10_cover.jpg-") && made[0].ends_with("-w480.jpg"), "{made:?}");
        std::fs::write(thumbs_dir(&art).join(&made[0]), b"kept").unwrap();
        assert_eq!(serve(&art, "10_cover.jpg", 480).unwrap().0, b"kept", "the stored copy is read, not made again");
        assert_eq!(size_of(&serve(&art, "10_cover.jpg", 240).unwrap().0), (240, 360));
        assert_eq!(thumbs(&art).len(), 2, "one copy per width");
        std::fs::remove_dir_all(&art).ok();
    }

    #[test]
    fn a_changed_cover_gets_a_new_copy_and_the_old_ones_go() {
        let art = scratch("changed");
        std::fs::write(art.join("10_cover.jpg"), jpeg(600, 900)).unwrap();
        serve(&art, "10_cover.jpg", 480).unwrap();
        serve(&art, "10_cover.jpg", 240).unwrap();
        std::fs::write(art.join("10_cover.jpg"), jpeg(400, 600)).unwrap();
        assert_eq!(size_of(&serve(&art, "10_cover.jpg", 240).unwrap().0), (240, 360));
        let left = thumbs(&art);
        assert_eq!(left.len(), 1, "making the new copy removed both old ones: {left:?}");
        std::fs::remove_dir_all(&art).ok();
    }

    #[test]
    fn webp_small_wide_missing_and_broken_pictures_are_served_as_they_are() {
        let art = scratch("plain");
        std::fs::write(art.join("10_custom.webp"), b"RIFF....WEBP").unwrap();
        std::fs::write(art.join("11_wide.jpg"), jpeg(920, 430)).unwrap();
        std::fs::write(art.join("12_cover.jpg"), jpeg(200, 300)).unwrap();
        std::fs::write(art.join("13_cover.jpg"), [0xff, 0xd8, 0xff, 0, 1, 2, 3, 4, 5]).unwrap();
        for name in ["10_custom.webp", "11_wide.jpg", "12_cover.jpg", "13_cover.jpg", "14_cover.jpg"] {
            assert!(serve(&art, name, 480).is_none(), "{name}");
        }
        assert!(thumbs(&art).is_empty());
        std::fs::remove_dir_all(&art).ok();
    }

    #[test]
    fn a_transparent_png_stays_a_png() {
        let art = scratch("alpha");
        std::fs::write(art.join("local_x_portrait.png"), png_with_alpha(600, 900)).unwrap();
        let (bytes, content_type) = serve(&art, "local_x_portrait.png", 240).unwrap();
        assert_eq!((size_of(&bytes), content_type), ((240, 360), "image/png"));
        assert!(thumbs(&art)[0].ends_with("-w240.png"));
        std::fs::remove_dir_all(&art).ok();
    }

    #[test]
    fn copies_go_with_their_cover_and_the_sweep_takes_only_stale_ones() {
        let art = scratch("sweep");
        std::fs::write(art.join("10_cover.jpg"), jpeg(600, 900)).unwrap();
        std::fs::write(art.join("11_cover.jpg"), jpeg(600, 900)).unwrap();
        std::fs::write(art.join("12_cover.jpg"), jpeg(600, 900)).unwrap();
        for name in ["10_cover.jpg", "11_cover.jpg", "12_cover.jpg"] {
            serve(&art, name, 480).unwrap();
        }
        std::fs::write(thumbs_dir(&art).join("notes.txt"), b"x").unwrap();
        std::fs::write(thumbs_dir(&art).join("10_cover.jpg-1-2-w480.jpg.abc.part"), b"x").unwrap();

        crate::cover_files::remove_kind(&art, "10", moth_core::covers::ArtKind::Cover);
        assert!(!thumbs(&art).iter().any(|n| n.starts_with("10_cover.jpg-") && n.ends_with(".jpg")), "removing a cover removes its copies");

        std::fs::remove_file(art.join("11_cover.jpg")).unwrap();
        let now = std::time::SystemTime::now();
        crate::cover_files::clear_stale_thumbs(&art, now);
        let left = thumbs(&art);
        assert!(left.iter().any(|n| n.starts_with("12_cover.jpg-")), "a current copy stays: {left:?}");
        assert!(!left.iter().any(|n| n.starts_with("11_cover.jpg-")), "a copy whose cover went is swept: {left:?}");
        assert!(left.contains(&"notes.txt".to_string()) && left.iter().any(|n| n.ends_with(".part")), "unknown files and a fresh temp file stay: {left:?}");
        crate::cover_files::clear_stale_thumbs(&art, now + std::time::Duration::from_secs(crate::cover_files::PART_MIN_AGE_SECS + 5));
        assert!(!thumbs(&art).iter().any(|n| n.ends_with(".part")));
        std::fs::remove_dir_all(&art).ok();
    }
}
