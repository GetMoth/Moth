use std::collections::{BTreeSet, HashMap};
use std::io::Cursor;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use moth_core::covers::{store_art_id, ArtKind};

use crate::cover_files::{key_of, remove_kind, store_kind, ArtFile, ArtIndex};

pub const MAX_WANT: usize = 200;
pub const MAX_FILES_PER_PASS: usize = 60;
pub const MAX_FILE_BYTES: usize = 120 * 1024;
pub const MAX_PASS_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const SEND_WIDTH: u32 = 400;
const SEND_HEIGHT: u32 = 600;
const MIN_SIDE: u32 = 16;
const MAX_RECEIVED_WIDTH: u32 = 1000;
const MAX_RECEIVED_HEIGHT: u32 = 1500;
const MAX_SOURCE_SIDE: u32 = 8000;
const MAX_DECODE_BYTES: u64 = 320 * 1024 * 1024;
const QUALITIES: [u8; 5] = [82, 70, 58, 45, 32];
const GIVE_UP_FOR: Duration = Duration::from_secs(6 * 3600);

static NOT_ON_PEER: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

/// Letters, digits, `_` and `-` only, at most 80 bytes: no separator, dot or drive can appear.
pub fn strict_key(text: &str) -> bool {
    !text.is_empty() && text.len() <= 80 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The kind names a peer may send: every real picture, never the user's own pick and never an icon.
pub fn receivable_kind(name: &str) -> Option<ArtKind> {
    ArtKind::from_suffix(name).filter(|k| !matches!(k, ArtKind::Custom | ArtKind::Icon))
}

/// What the PC calls the picture when it sends it: a picture the person chose on the PC travels as a
/// portrait, so it never arrives under the kind the phone reserves for its own choice.
pub fn sent_kind(kind: ArtKind) -> ArtKind {
    if kind == ArtKind::Custom {
        ArtKind::Portrait
    } else {
        kind
    }
}

pub fn remember_missing(keys: &[String]) {
    let mut held = NOT_ON_PEER.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    held.retain(|_, at| now.duration_since(*at) < GIVE_UP_FOR);
    for key in keys.iter().take(MAX_WANT) {
        held.insert(key.clone(), now);
    }
}

fn backed_off(key: &str) -> bool {
    let held = NOT_ON_PEER.lock().unwrap_or_else(|e| e.into_inner());
    held.get(key).is_some_and(|at| at.elapsed() < GIVE_UP_FOR)
}

/// The keys of library games that have no picture except an icon, games a store cannot serve first,
/// without those the peer already said it lacks. At most `MAX_WANT`.
pub fn wanted(art_dir: &Path, appids: &[String]) -> Vec<String> {
    wanted_with(art_dir, appids, &backed_off)
}

pub fn wanted_with(art_dir: &Path, appids: &[String], skip: &dyn Fn(&str) -> bool) -> Vec<String> {
    let index = ArtIndex::scan(art_dir);
    let mut seen = BTreeSet::new();
    let mut local = Vec::new();
    let mut stores = Vec::new();
    for appid in appids {
        let Some(key) = key_of(appid) else { continue };
        if index.kinds(&key).iter().any(|k| *k != ArtKind::Icon) || skip(&key) || !seen.insert(key.clone()) {
            continue;
        }
        if store_art_id(appid).is_some() {
            stores.push(key);
        } else {
            local.push(key);
        }
    }
    local.extend(stores);
    local.truncate(MAX_WANT);
    local
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    limits
}

fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// Decodes a PNG or JPEG, scales it down to fit 400x600 and writes a JPEG of at most `MAX_FILE_BYTES`.
pub fn reencode(bytes: &[u8]) -> Option<Vec<u8>> {
    let format = format_of(bytes)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder).ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    if picture.width() < MIN_SIDE || picture.height() < MIN_SIDE {
        return None;
    }
    let mut rgb = fit(picture, SEND_WIDTH, SEND_HEIGHT).to_rgb8();
    for _ in 0..4 {
        for quality in QUALITIES {
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).ok()?;
            if out.len() <= MAX_FILE_BYTES {
                return Some(out);
            }
        }
        let (w, h) = (rgb.width() * 3 / 4, rgb.height() * 3 / 4);
        if w < MIN_SIDE || h < MIN_SIDE {
            return None;
        }
        rgb = DynamicImage::ImageRgb8(rgb).resize_exact(w, h, image::imageops::FilterType::Lanczos3).to_rgb8();
    }
    None
}

fn fit(picture: DynamicImage, width: u32, height: u32) -> DynamicImage {
    if picture.width() <= width && picture.height() <= height {
        picture
    } else {
        picture.resize(width, height, image::imageops::FilterType::Lanczos3)
    }
}

pub struct Outgoing {
    pub key: String,
    pub kind: ArtKind,
    pub bytes: Vec<u8>,
}

#[cfg(test)]
#[derive(Default)]
pub struct Reply {
    pub files: Vec<Outgoing>,
    pub missing: Vec<String>,
}

fn read_inside(art_dir: &Path, file: &ArtFile) -> Option<Vec<u8>> {
    if file.name.contains(['/', '\\']) || file.name.contains("..") {
        return None;
    }
    let path = art_dir.join(&file.name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SOURCE_BYTES {
        return None;
    }
    std::fs::read(path).ok()
}

/// The pictures this device holds for the asked keys, each handed to `send` as soon as it is re-encoded, so
/// the phone hears from the PC while the next one is made. A key that is not strict is ignored; a key with no
/// real picture, or one that cannot be re-encoded, is in the answered missing list. `more` is asked before
/// each picture; once it says no, the keys not reached are neither sent nor listed, so the phone asks again.
pub fn answer_each(art_dir: &Path, asked: &[String], more: &dyn Fn() -> bool, send: &mut dyn FnMut(Outgoing) -> anyhow::Result<()>) -> anyhow::Result<Vec<String>> {
    let index = ArtIndex::scan(art_dir);
    let mut missing = Vec::new();
    let (mut files, mut total) = (0, 0);
    let mut seen = BTreeSet::new();
    for key in asked.iter().take(MAX_WANT) {
        if files >= MAX_FILES_PER_PASS || total >= MAX_PASS_BYTES || !more() {
            break;
        }
        if !strict_key(key) || !seen.insert(key.as_str()) {
            continue;
        }
        let real: Vec<ArtKind> = index.kinds(key).into_iter().filter(|k| *k != ArtKind::Icon).collect();
        let sent = moth_core::covers::resolve(&real).and_then(|kind| {
            let file = index.file(key, kind)?;
            Some((kind, reencode(&read_inside(art_dir, file)?)?))
        });
        match sent {
            Some((kind, bytes)) => {
                files += 1;
                total += bytes.len();
                send(Outgoing { key: key.clone(), kind: sent_kind(kind), bytes })?;
            }
            None => missing.push(key.clone()),
        }
    }
    Ok(missing)
}

/// `answer_each` gathered into one reply, for the tests.
#[cfg(test)]
pub fn answer(art_dir: &Path, asked: &[String]) -> Reply {
    let mut files = Vec::new();
    let missing = answer_each(art_dir, asked, &|| true, &mut |file| {
        files.push(file);
        Ok(())
    })
    .expect("gathering cannot fail");
    Reply { files, missing }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    BadKey,
    BadKind,
    NotAsked,
    TooLarge,
    NotAPicture,
    BadSize,
    AlreadyHasArt,
    CouldNotSave,
}

/// Checks one received file and stores it as `{key}_{kind}.{ext}` under a name built here. `asked` is
/// what this device requested; `index` is the art folder as scanned before the exchange.
pub fn receive(art_dir: &Path, index: &ArtIndex, asked: &BTreeSet<String>, key: &str, kind: &str, bytes: &[u8]) -> Result<ArtKind, Refusal> {
    if !strict_key(key) {
        return Err(Refusal::BadKey);
    }
    let kind = receivable_kind(kind).ok_or(Refusal::BadKind)?;
    if !asked.contains(key) {
        return Err(Refusal::NotAsked);
    }
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let format = format_of(bytes).ok_or(Refusal::NotAPicture)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let decoder = reader.into_decoder().map_err(|_| Refusal::NotAPicture)?;
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    if !(MIN_SIDE..=MAX_RECEIVED_WIDTH).contains(&w) || !(MIN_SIDE..=MAX_RECEIVED_HEIGHT).contains(&h) {
        return Err(Refusal::BadSize);
    }
    DynamicImage::from_decoder(decoder).map_err(|_| Refusal::NotAPicture)?;
    if index.kinds(key).iter().any(|k| *k != ArtKind::Icon) {
        return Err(Refusal::AlreadyHasArt);
    }
    let ext = if format == ImageFormat::Png { "png" } else { "jpg" };
    if !store_kind(art_dir, key, kind, ext, bytes) {
        return Err(Refusal::CouldNotSave);
    }
    remove_kind(art_dir, key, ArtKind::Icon);
    Ok(kind)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-cover-sync-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub(crate) fn picture(w: u32, h: u32, jpeg: bool) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 128]));
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img).write_to(&mut out, if jpeg { ImageFormat::Jpeg } else { ImageFormat::Png }).unwrap();
        out.into_inner()
    }

    fn asked(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn only_plain_keys_pass_and_no_key_can_name_a_path() {
        for bad in ["", "..", "../x", "a/b", "a\\b", "/etc/passwd", "a.b", "C:x", "a b", &"x".repeat(81)] {
            assert!(!strict_key(bad), "{bad}");
        }
        assert!(strict_key("local_my-game_2") && strict_key(&"x".repeat(80)));
    }

    #[test]
    fn the_kind_list_is_closed_and_leaves_out_the_users_pick_and_icons() {
        for ok in ["portrait", "cover", "sgdb", "lutris", "wide"] {
            assert!(receivable_kind(ok).is_some(), "{ok}");
        }
        for bad in ["custom", "icon", "hero", "try1", "", "../portrait", "Portrait"] {
            assert!(receivable_kind(bad).is_none(), "{bad}");
        }
        assert_eq!(sent_kind(ArtKind::Custom), ArtKind::Portrait);
        assert_eq!(sent_kind(ArtKind::Wide), ArtKind::Wide);
    }

    #[test]
    fn a_big_cover_is_scaled_to_the_phone_and_stays_under_the_cap() {
        let small = reencode(&picture(1200, 1800, false)).unwrap();
        assert!(small.len() <= MAX_FILE_BYTES);
        let decoded = image::load_from_memory(&small).unwrap();
        assert!(decoded.width() <= SEND_WIDTH && decoded.height() <= SEND_HEIGHT);
        let mut state = 0x9e3779b97f4a7c15u64;
        let noise = image::RgbImage::from_fn(900, 1300, |_, _| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            image::Rgb([state as u8, (state >> 8) as u8, (state >> 16) as u8])
        });
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(noise).write_to(&mut png, ImageFormat::Png).unwrap();
        assert!(reencode(&png.into_inner()).is_some_and(|b| b.len() <= MAX_FILE_BYTES), "noise is shrunk until it fits");
        assert!(reencode(b"not a picture").is_none());
        assert!(reencode(&picture(8, 8, true)).is_none(), "too small to be a cover");
    }

    #[test]
    fn answer_sends_the_best_real_picture_and_lists_the_rest_as_missing() {
        let dir = scratch("answer");
        std::fs::write(dir.join("a_wide.png"), picture(300, 150, false)).unwrap();
        std::fs::write(dir.join("a_cover.jpg"), picture(600, 900, true)).unwrap();
        std::fs::write(dir.join("a_icon.png"), picture(100, 100, false)).unwrap();
        std::fs::write(dir.join("b_custom.png"), picture(300, 450, false)).unwrap();
        std::fs::write(dir.join("c_icon.png"), picture(100, 100, false)).unwrap();
        std::fs::write(dir.join("d_cover.png"), b"garbage").unwrap();
        let keys: Vec<String> = ["a", "b", "c", "d", "../a", "nothing", "a"].iter().map(|s| s.to_string()).collect();
        let reply = answer(&dir, &keys);
        let sent: Vec<(&str, ArtKind)> = reply.files.iter().map(|f| (f.key.as_str(), f.kind)).collect();
        assert_eq!(sent, [("a", ArtKind::Cover), ("b", ArtKind::Portrait)]);
        assert_eq!(reply.missing, ["c", "d", "nothing"], "an icon is never sent, a traversal key is ignored");
        assert!(reply.files.iter().all(|f| f.bytes.len() <= MAX_FILE_BYTES));
    }

    #[test]
    fn a_symlink_in_the_art_folder_is_not_followed() {
        #[cfg(unix)]
        {
            let dir = scratch("link");
            let outside = scratch("link-outside");
            std::fs::write(outside.join("secret.png"), picture(300, 450, false)).unwrap();
            std::os::unix::fs::symlink(outside.join("secret.png"), dir.join("s_portrait.png")).unwrap();
            let reply = answer(&dir, &["s".to_string()]);
            assert!(reply.files.is_empty() && reply.missing == ["s"]);
        }
    }

    #[test]
    fn each_picture_is_sent_before_the_next_is_made_and_a_stop_leaves_the_rest_unlisted() {
        let dir = scratch("stream");
        for k in ["a", "b", "c"] {
            std::fs::write(dir.join(format!("{k}_portrait.jpg")), picture(300, 450, true)).unwrap();
        }
        let keys: Vec<String> = ["a", "nothing", "b", "c"].iter().map(|s| s.to_string()).collect();
        let steps = std::cell::RefCell::new(Vec::<String>::new());
        let more = || {
            steps.borrow_mut().push("more".into());
            steps.borrow().iter().filter(|s| s.starts_with("sent")).count() < 2
        };
        let missing = answer_each(&dir, &keys, &more, &mut |file| {
            steps.borrow_mut().push(format!("sent {}", file.key));
            Ok(())
        })
        .unwrap();
        assert_eq!(steps.into_inner(), ["more", "sent a", "more", "more", "sent b", "more"]);
        assert_eq!(missing, ["nothing"], "c was not reached, so it is not listed as missing");
        let failed = answer_each(&dir, &keys, &|| true, &mut |_| anyhow::bail!("the phone hung up"));
        assert!(failed.is_err(), "a failed send ends the answer");
    }

    #[test]
    fn answer_stops_at_the_file_cap() {
        let dir = scratch("cap");
        let one = picture(300, 450, true);
        let keys: Vec<String> = (0..MAX_FILES_PER_PASS + 10).map(|i| format!("g{i}")).collect();
        for k in &keys {
            std::fs::write(dir.join(format!("{k}_portrait.jpg")), &one).unwrap();
        }
        assert_eq!(answer(&dir, &keys).files.len(), MAX_FILES_PER_PASS);
    }

    #[test]
    fn a_received_cover_is_stored_under_our_own_name_and_replaces_the_icon() {
        let dir = scratch("store");
        std::fs::write(dir.join("g_icon.png"), picture(100, 100, false)).unwrap();
        let index = ArtIndex::scan(&dir);
        let kind = receive(&dir, &index, &asked(&["g"]), "g", "cover", &picture(300, 450, true)).unwrap();
        assert_eq!(kind, ArtKind::Cover);
        assert!(dir.join("g_cover.jpg").is_file());
        assert!(!dir.join("g_icon.png").exists(), "real art wins over the icon");
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".part") || e.file_name().to_string_lossy().ends_with(".miss")));
    }

    #[test]
    fn adversarial_files_are_refused_and_nothing_is_written() {
        let dir = scratch("evil");
        std::fs::write(dir.join("own_custom.png"), picture(300, 450, false)).unwrap();
        std::fs::write(dir.join("fine_portrait.jpg"), picture(300, 450, true)).unwrap();
        let index = ArtIndex::scan(&dir);
        let want = asked(&["g", "own", "fine"]);
        let ok = picture(300, 450, true);
        let huge = vec![0xff, 0xd8, 0xff, 0xe0].into_iter().chain(std::iter::repeat_n(0u8, MAX_FILE_BYTES)).collect::<Vec<u8>>();
        let wide_side = {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(image::RgbImage::new(1100, 100)).write_to(&mut out, ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let cases: [(&str, &str, &[u8], Refusal); 11] = [
            ("../escape", "cover", &ok, Refusal::BadKey),
            ("a/b", "cover", &ok, Refusal::BadKey),
            ("/abs", "cover", &ok, Refusal::BadKey),
            ("g", "custom", &ok, Refusal::BadKind),
            ("g", "icon", &ok, Refusal::BadKind),
            ("g", "weird", &ok, Refusal::BadKind),
            ("stranger", "cover", &ok, Refusal::NotAsked),
            ("g", "cover", &huge, Refusal::TooLarge),
            ("g", "cover", b"<html>not an image</html>", Refusal::NotAPicture),
            ("g", "cover", &wide_side, Refusal::BadSize),
            ("fine", "cover", &ok, Refusal::AlreadyHasArt),
        ];
        for (key, kind, bytes, want_refusal) in cases {
            assert_eq!(receive(&dir, &index, &want, key, kind, bytes), Err(want_refusal), "{key} {kind}");
        }
        assert_eq!(receive(&dir, &index, &want, "own", "cover", &ok), Err(Refusal::AlreadyHasArt), "a chosen cover is never overwritten");
        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["fine_portrait.jpg", "own_custom.png"]);
        let png = picture(300, 450, false);
        let truncated = &png[..png.len() / 2];
        assert_eq!(receive(&dir, &index, &want, "g", "cover", truncated), Err(Refusal::NotAPicture));
    }

    #[test]
    fn wanted_lists_games_with_no_real_art_local_ones_first_and_skips_backed_off_keys() {
        let dir = scratch("wanted");
        std::fs::write(dir.join("have_cover.jpg"), picture(300, 450, true)).unwrap();
        std::fs::write(dir.join("iconly_icon.png"), picture(100, 100, false)).unwrap();
        let appids: Vec<String> = ["440", "have", "local:iconly", "epic:x", "gog:12", "local:iconly", "bad/id", "local:later"].iter().map(|s| s.to_string()).collect();
        let list = wanted_with(&dir, &appids, &|k| k == "local_later");
        assert_eq!(list, ["local_iconly", "epic_x", "440", "gog_12"]);
    }
}
