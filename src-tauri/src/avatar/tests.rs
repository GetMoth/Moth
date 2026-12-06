use super::*;
use image::{ImageBuffer, Rgb, Rgba};
use tauri::http::{Request, StatusCode};

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-avatar-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn encoded(w: u32, h: u32, format: ImageFormat) -> Vec<u8> {
    let rgb = ImageBuffer::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(rgb).write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    encoded(w, h, ImageFormat::Png)
}

fn get(data_dir: &Path, uri: &str, origin: Option<&str>) -> tauri::http::Response<std::borrow::Cow<'static, [u8]>> {
    let mut request = Request::builder().uri(uri);
    if let Some(origin) = origin {
        request = request.header("Origin", origin);
    }
    crate::serve(data_dir, request.body(Vec::new()).unwrap())
}

#[test]
fn png_and_jpeg_pictures_are_accepted_and_come_out_as_a_256_square_png() {
    for bytes in [png(300, 200), encoded(500, 320, ImageFormat::Jpeg), png(1000, 1000)] {
        let out = process(&bytes).unwrap();
        assert!(out.starts_with(&[0x89, b'P', b'N', b'G']));
        let decoded = image::load_from_memory_with_format(&out, ImageFormat::Png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (SIZE, SIZE));
    }
}

#[test]
fn the_crop_is_the_centre_square() {
    let wide = ImageBuffer::from_fn(400, 100, |x, _| if x < 150 { Rgba([255, 0, 0, 255]) } else if x < 250 { Rgba([0, 255, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
    let mut src = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(wide).write_to(&mut src, ImageFormat::Png).unwrap();
    let out = image::load_from_memory(&process(&src.into_inner()).unwrap()).unwrap().to_rgba8();
    for (x, y) in [(10, 10), (128, 128), (245, 245)] {
        assert_eq!(out.get_pixel(x, y).0, [0, 255, 0, 255], "{x},{y}");
    }
}

#[test]
fn what_is_not_a_png_or_jpeg_picture_is_refused_in_plain_words() {
    let mut cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="300"><rect width="300" height="300"/></svg>"#.to_vec(), NOT_A_PICTURE),
        ("gif renamed", [b"GIF89a".as_slice(), &[0; 2000]].concat(), NOT_A_PICTURE),
        ("text", b"just some words, not a picture".repeat(40), NOT_A_PICTURE),
        ("empty", Vec::new(), NOT_A_PICTURE),
        ("truncated png", png(300, 300)[..120].to_vec(), NOT_A_PICTURE),
        ("truncated jpeg", encoded(300, 300, ImageFormat::Jpeg)[..200].to_vec(), NOT_A_PICTURE),
        ("png header only", [&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], &[0; 40]].concat(), NOT_A_PICTURE),
        ("tiny", png(8, 8), TOO_SMALL),
        ("webp", [b"RIFF".as_slice(), &[0, 0, 0, 0], b"WEBP", &[0; 64]].concat(), WEBP_UNSUPPORTED),
    ];
    cases.push(("oversized", [&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], &vec![0u8; MAX_PICKED_BYTES]].concat(), "Picture is too large. Use one under 8 MB."));
    for (name, bytes, sentence) in cases {
        assert_eq!(process(&bytes), Err(sentence), "{name}");
    }
}

#[test]
fn a_picture_with_absurd_dimensions_is_refused_before_it_is_decoded() {
    let mut header = png(64, 64);
    header[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    header[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    assert!(process(&header).is_err());
}

#[test]
fn the_original_metadata_does_not_survive() {
    let mut with_text = png(300, 300);
    let marker = b"SECRET-LOCATION-TAG";
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&(marker.len() as u32 + 8).to_be_bytes());
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(b"Comment\0");
    chunk.extend_from_slice(marker);
    chunk.extend_from_slice(&[0, 0, 0, 0]);
    with_text.splice(33..33, chunk);
    let out = process(&with_text).unwrap();
    assert!(!out.windows(marker.len()).any(|w| w == marker));
}

#[test]
fn a_stored_picture_is_replaced_atomically_with_owner_only_access_and_no_temp_left() {
    let dir = scratch();
    let first = process(&png(300, 300)).unwrap();
    store(&dir, &first).unwrap();
    assert_eq!(current(&dir), Some(first.clone()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path(&dir)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let second = process(&png(280, 400)).unwrap();
    store(&dir, &second).unwrap();
    assert_eq!(current(&dir), Some(second));
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(names, [FILE]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn undo_puts_the_previous_picture_back_or_none() {
    let dir = scratch();
    let old = process(&png(300, 300)).unwrap();
    store(&dir, &old).unwrap();
    store(&dir, &process(&png(200, 200)).unwrap()).unwrap();
    restore(&dir, &Some(old.clone())).unwrap();
    assert_eq!(current(&dir), Some(old));
    restore(&dir, &None).unwrap();
    assert!(current(&dir).is_none() && url(&dir).is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn reading_a_chosen_file_stops_at_the_cap() {
    fn read_picked(path: &Path) -> Result<Vec<u8>, String> {
        crate::change_cover::read_capped(std::fs::File::open(path).map_err(|e| e.to_string())?)
    }
    let dir = scratch();
    let big = dir.join("big.png");
    std::fs::write(&big, vec![0u8; MAX_PICKED_BYTES + 10]).unwrap();
    assert_eq!(read_picked(&big).unwrap().len(), MAX_PICKED_BYTES + 1);
    assert!(read_picked(&dir.join("missing.png")).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_address_exists_only_with_a_picture_and_changes_with_it() {
    let dir = scratch();
    assert!(url(&dir).is_none());
    store(&dir, &process(&png(300, 300)).unwrap()).unwrap();
    let first = url(&dir).unwrap();
    assert!(first.contains("/avatar?v="), "{first}");
    std::thread::sleep(std::time::Duration::from_millis(15));
    store(&dir, &process(&png(300, 300)).unwrap()).unwrap();
    assert_ne!(url(&dir).unwrap(), first);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_protocol_serves_the_one_file_and_nothing_else() {
    let dir = scratch();
    assert_eq!(get(&dir, "art://localhost/avatar", None).status(), StatusCode::NOT_FOUND);
    let bytes = process(&png(300, 300)).unwrap();
    store(&dir, &bytes).unwrap();
    std::fs::write(dir.join("moth.sqlite3"), b"secret").unwrap();
    let ok = get(&dir, "art://localhost/avatar?v=123", Some("tauri://localhost"));
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(ok.headers().get("Content-Type").unwrap(), "image/png");
    assert_eq!(ok.headers().get("X-Content-Type-Options").unwrap(), "nosniff");
    assert_eq!(ok.headers().get("Access-Control-Allow-Origin").unwrap(), "tauri://localhost");
    assert_eq!(ok.body().as_ref(), bytes.as_slice());
    assert!(get(&dir, "art://localhost/avatar", Some("https://evil.test")).headers().get("Access-Control-Allow-Origin").is_none());
    for probe in ["/avatar.png", "/avatar/", "/avatar/../moth.sqlite3", "/../avatar", "/%2e%2e/moth.sqlite3", "/moth.sqlite3", "/art/../avatar.png"] {
        let resp = get(&dir, &format!("art://localhost{probe}"), None);
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{probe}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(unix)]
#[test]
fn a_symlinked_avatar_is_never_served() {
    let dir = scratch();
    let secret = dir.join("secret.txt");
    std::fs::write(&secret, b"top secret").unwrap();
    std::os::unix::fs::symlink(&secret, path(&dir)).unwrap();
    assert!(current(&dir).is_none() && url(&dir).is_none());
    assert_eq!(get(&dir, "art://localhost/avatar", None).status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_backup_json_never_mentions_the_picture() {
    let dir = scratch();
    store(&dir, &process(&png(300, 300)).unwrap()).unwrap();
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let json = crate::backup::to_json(&crate::backup::build(&conn, "2026-10-15T10:00:00").unwrap()).unwrap();
    assert!(!json.contains("avatar"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_failed_view_after_removing_the_picture_puts_it_back_and_leaves_no_undo_token() {
    let dir = scratch();
    let old = process(&png(300, 300)).unwrap();
    store(&dir, &old).unwrap();
    let undo = UndoStore::default();
    let before = current(&dir);
    remove(&dir);
    let err = changed_with(moth_core::i18n::Lang::English, &dir, &undo, before, "Profile picture removed.", false, || Err("settings unavailable".to_string())).unwrap_err();
    assert_eq!(err, "settings unavailable");
    assert_eq!(current(&dir), Some(old), "the picture is back");
    assert_eq!(undo.held(), 0, "a failed change leaves no undo entry");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_picture_wider_than_the_limit_says_so_instead_of_calling_it_no_picture() {
    assert_eq!(process(&png(MAX_SIDE + 1, 40)), Err(TOO_BIG_SIDES));
}

fn noisy_png(side: u32) -> Vec<u8> {
    let mut x = 12345u32;
    let img = ImageBuffer::from_fn(side, side, |_, _| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        Rgba([(x >> 8) as u8, (x >> 16) as u8, (x >> 24) as u8, 255])
    });
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn side_of(text: &str) -> u32 {
    image::load_from_memory(&BASE64.decode(text).unwrap()).unwrap().width()
}

#[test]
fn the_synced_copy_keeps_the_full_256_picture_and_comes_back_whole() {
    let copy = synced_copy(&png(256, 256)).unwrap();
    assert_eq!(side_of(&copy), 256);
    assert!(synced_valid(&copy));
    assert_eq!(side_of(&BASE64.encode(synced_bytes(&copy).unwrap())), 256);
}

#[test]
fn a_busy_picture_whose_full_copy_would_not_fit_travels_at_half_the_side() {
    let copy = synced_copy(&noisy_png(256)).unwrap();
    assert!(copy.len() <= MAX_SYNCED_B64 && synced_valid(&copy));
    assert!(side_of(&copy) == 256 || side_of(&copy) == 128);
}

#[test]
fn an_older_128_copy_still_applies() {
    let old = BASE64.encode(png(128, 128));
    assert!(synced_valid(&old));
    assert!(synced_bytes(&old).is_some());
}

#[test]
fn an_oversized_or_damaged_copy_is_refused_and_only_an_empty_one_means_removed() {
    assert!(!synced_valid(&"A".repeat(MAX_SYNCED_B64 + 1)));
    assert!(!synced_valid(&BASE64.encode(png(600, 600))));
    assert!(!synced_valid(&BASE64.encode(b"not a picture")));
    assert!(synced_valid(""));
}
