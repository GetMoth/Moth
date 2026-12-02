use crate::ipc::IpcResult;
use base64::Engine;
use serde::Serialize;
use tauri::image::Image;
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;

pub const MAX_SHARE_PNG_BYTES: usize = 20 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
const DEFAULT_NAME: &str = "moth-share.png";

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SaveShareResult {
    /// False when the person closed the dialog.
    pub saved: bool,
    pub path: Option<String>,
}

fn decode_png(base64_png: &str) -> Result<Vec<u8>, String> {
    let payload = base64_png.split_once(',').map(|(_, b)| b).unwrap_or(base64_png);
    if payload.len() > MAX_SHARE_PNG_BYTES / 3 * 4 + 8 {
        return Err("image too large".to_string());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload).map_err(|_| "invalid image data".to_string())?;
    check_png(&bytes)?;
    Ok(bytes)
}

fn check_png(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_SHARE_PNG_BYTES {
        return Err("image too large".to_string());
    }
    if !bytes.starts_with(&PNG_SIGNATURE) {
        return Err("expected a PNG".to_string());
    }
    Ok(())
}

/// A safe default file name: letters, digits, `-` and `_`, always ending `.png`.
fn suggested_file_name(name: &str) -> String {
    let stem = name.trim().trim_end_matches(".png").trim_end_matches(".PNG");
    let clean: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(60).collect();
    if clean.is_empty() {
        DEFAULT_NAME.to_string()
    } else {
        format!("{clean}.png")
    }
}

const MAX_SIDE: u32 = 8000;
const MAX_PIXELS: u64 = 32 * 1024 * 1024;

fn decode_rgba(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| "not a valid PNG".to_string())?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err("image too large".to_string());
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let info = reader.next_frame(&mut buf).map_err(|_| "not a valid PNG".to_string())?;
    buf.truncate(info.buffer_size());
    Ok((to_rgba(buf, info.color_type), info.width, info.height))
}

fn to_rgba(pixels: Vec<u8>, color: png::ColorType) -> Vec<u8> {
    match color {
        png::ColorType::Rgba => pixels,
        png::ColorType::Rgb => pixels.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => pixels.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
    }
}

/// Opens the native Save dialog and writes the PNG there. The webview never supplies a path.
#[tauri::command]
pub async fn save_share_image(app: AppHandle, png: String, suggested_name: String) -> IpcResult<SaveShareResult> {
    let bytes = decode_png(&png)?;
    let picked = app.dialog().file().set_file_name(suggested_file_name(&suggested_name)).add_filter("PNG image", &["png"]).blocking_save_file();
    let Some(picked) = picked else { return Ok(SaveShareResult { saved: false, path: None }) };
    let shown = crate::data_io::picked_label_for(&app, &picked);
    crate::data_io::write_picked(&app, picked, &bytes)?;
    Ok(SaveShareResult { saved: true, path: Some(shown) })
}

/// Hands the PNG to the system share sheet where the platform has one (the phone); "unsupported" elsewhere.
/// The file goes in the app's cache folder under a name Moth picks, never a path from the page.
#[tauri::command(async)]
pub fn share_with_system(app: AppHandle, png: String, suggested_name: String) -> IpcResult<String> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let bytes = decode_png(&png)?;
        let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("share");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(suggested_file_name(&suggested_name));
        std::fs::write(&file, &bytes).map_err(|e| format!("could not prepare the image: {e}"))?;
        crate::android_bridge::share_image(&file).map_err(|e| e.to_string())?;
        Ok("shared".into())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (&app, &png, &suggested_name);
        Ok("unsupported".into())
    }
}

const SHARE_KEEP: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// Deletes shared images in `dir` last written more than a day before `now`; answers how many.
pub fn sweep_old_shares(dir: &std::path::Path, now: std::time::SystemTime) -> u32 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let old = |path: &std::path::Path| std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > SHARE_KEEP);
    entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && old(&e.path()) && std::fs::remove_file(e.path()).is_ok()).count() as u32
}

/// On the phone, clears images shared on earlier days from the cache folder.
pub fn sweep_on_start(app: &AppHandle) {
    if !cfg!(target_os = "android") {
        return;
    }
    use tauri::Manager;
    if let Ok(cache) = app.path().app_cache_dir() {
        let now = std::time::SystemTime::now();
        sweep_old_shares(&cache.join("share"), now);
        sweep_old_shares(&cache.join("update"), now);
    }
}

/// Puts the PNG on the system clipboard as an image.
#[tauri::command]
pub async fn copy_share_image(app: AppHandle, png: String) -> IpcResult<()> {
    let bytes = decode_png(&png)?;
    let (rgba, width, height) = decode_rgba(&bytes)?;
    Ok(app.clipboard().write_image(&Image::new_owned(rgba, width, height)).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_images_older_than_a_day_are_swept() {
        let dir = std::env::temp_dir().join(format!("moth-share-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        for (name, age_hours) in [("old.png", 30u64), ("new.png", 2)] {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(age_hours * 3600)).unwrap();
        }
        assert_eq!(sweep_old_shares(&dir, now), 1);
        assert!(!dir.join("old.png").exists() && dir.join("new.png").exists());
        assert_eq!(sweep_old_shares(&dir.join("missing"), now), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_png_header_claiming_a_huge_image_is_refused_before_anything_is_allocated() {
        fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let body: Vec<u8> = name.iter().chain(data).copied().collect();
            let mut crc = u32::MAX;
            for byte in &body {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            out.extend_from_slice(&body);
            out.extend_from_slice(&(!crc).to_be_bytes());
        }
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&30000u32.to_be_bytes());
        ihdr.extend_from_slice(&30000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut bytes, b"IHDR", &ihdr);
        chunk(&mut bytes, b"IDAT", &[]);
        assert_eq!(decode_rgba(&bytes).unwrap_err(), "image too large");
    }

    fn tiny_png() -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, 2, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
        out
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn accepts_a_png_with_or_without_a_data_url_prefix() {
        let png = tiny_png();
        assert_eq!(decode_png(&b64(&png)).unwrap(), png);
        assert_eq!(decode_png(&format!("data:image/png;base64,{}", b64(&png))).unwrap(), png);
    }

    #[test]
    fn rejects_non_png_bytes_and_bad_base64() {
        assert_eq!(decode_png(&b64(b"\xff\xd8\xff jpeg")).unwrap_err(), "expected a PNG");
        assert_eq!(decode_png("***").unwrap_err(), "invalid image data");
        assert_eq!(decode_png("").unwrap_err(), "expected a PNG");
    }

    #[test]
    fn rejects_images_over_the_cap() {
        let mut big = PNG_SIGNATURE.to_vec();
        big.resize(MAX_SHARE_PNG_BYTES + 1, 0);
        assert_eq!(check_png(&big).unwrap_err(), "image too large");
        assert_eq!(decode_png(&b64(&big)).unwrap_err(), "image too large");
        big.truncate(MAX_SHARE_PNG_BYTES);
        assert!(check_png(&big).is_ok());
    }

    #[test]
    fn file_names_are_reduced_to_a_safe_png_name() {
        assert_eq!(suggested_file_name("moth-rewind-2026.png"), "moth-rewind-2026.png");
        assert_eq!(suggested_file_name("../../etc/passwd"), "etcpasswd.png");
        assert_eq!(suggested_file_name("a b/c\\d:e"), "abcde.png");
        assert_eq!(suggested_file_name("  "), DEFAULT_NAME);
        assert_eq!(suggested_file_name("???.png"), DEFAULT_NAME);
        assert!(suggested_file_name(&"x".repeat(500)).len() <= 64);
    }

    #[test]
    fn decodes_to_rgba() {
        let (rgba, w, h) = decode_rgba(&tiny_png()).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, [255, 0, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn a_truncated_png_does_not_decode() {
        let png = tiny_png();
        assert!(decode_rgba(&png[..20]).is_err());
    }
}
