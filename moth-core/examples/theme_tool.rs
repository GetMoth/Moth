//! Maintainer tool for paid theme packs. Run from the private `moth-themes` repo:
//!   cargo run --example theme_tool -- keygen <seed-file>        writes a new signing seed (hex, mode 600): licence or pack
//!   cargo run --example theme_tool -- public <seed-file>        prints the public key (hex) for src-tauri/licence_public_key.hex
//!   cargo run --example theme_tool -- packkey                   prints a fresh pack key (base64url)
//!   cargo run --example theme_tool -- packpublic <seed-file>    prints the pack public key as the `PUBLIC_KEY` line for moth-core/src/theme_pack.rs
//!   cargo run --example theme_tool -- seal <theme-dir> <key> <out.moththeme> <pack-seed-file>
//!       <theme-dir> holds theme.css, spec.json and optional effect.js and images/*; the theme id is the folder name;
//!       writes a format-2 pack signed with the pack seed (a seed made by keygen, never the licence seed)
//!   cargo run --example theme_tool -- licence <seed-file> <id> <holder> <issued YYYY-MM-DD> <theme>=<key>...
//!       prints a lifetime pack licence for those themes
use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
use moth_core::licence::{pack_licence, public_key, sign, PackKey};
use moth_core::theme_pack::{seal, PackContents, PackImage};
use std::io::Read;

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut out)).expect("read /dev/urandom");
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn seed_from(path: &str) -> [u8; 32] {
    let text = std::fs::read_to_string(path).expect("read seed file");
    let text = text.trim();
    assert_eq!(text.len(), 64, "seed file must hold 64 hex characters");
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).expect("hex");
    }
    out
}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", file] => {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut out = options.open(file).unwrap_or_else(|e| panic!("{file}: {e}; refusing to overwrite a signing seed"));
            std::io::Write::write_all(&mut out, format!("{}\n", hex(&random::<32>())).as_bytes()).expect("write seed");
            println!("seed written to {file}; its public key is {}", hex(&public_key(&seed_from(file))));
        }
        ["public", file] => println!("{}", hex(&public_key(&seed_from(file)))),
        ["packpublic", file] => {
            let bytes: Vec<String> = public_key(&seed_from(file)).iter().map(|b| format!("0x{b:02x}")).collect();
            println!("pub const PUBLIC_KEY: [u8; 32] = [{}];", bytes.join(", "));
        }
        ["packkey"] => println!("{}", URL_SAFE_NO_PAD.encode(random::<32>())),
        ["seal", dir, key, out, seed] => {
            let dir = std::path::Path::new(dir);
            let theme = dir.file_name().and_then(|n| n.to_str()).expect("theme folder name").to_string();
            let css = std::fs::read_to_string(dir.join("theme.css")).expect("theme.css");
            let spec = serde_json::from_str(&std::fs::read_to_string(dir.join("spec.json")).expect("spec.json")).expect("spec.json is JSON");
            let effect = match std::fs::read_to_string(dir.join("effect.js")) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => panic!("effect.js: {e}"),
            };
            let mut images = Vec::new();
            if let Ok(rd) = std::fs::read_dir(dir.join("images")) {
                let mut files: Vec<_> = rd.filter_map(Result::ok).collect();
                files.sort_by_key(|e| e.file_name());
                for e in files {
                    let name = e.file_name().to_string_lossy().to_string();
                    images.push(PackImage { mime: mime(&name).into(), data: STANDARD.encode(std::fs::read(e.path()).expect("image")), name });
                }
            }
            let bytes = seal(&PackContents { theme, css, spec, images, effect }, key, &random::<24>(), &seed_from(seed)).expect("seal");
            std::fs::write(out, &bytes).expect("write pack");
            println!("{out}: {} bytes", bytes.len());
        }
        ["licence", seed, id, holder, issued, packs @ ..] => {
            let keys: Vec<PackKey> = packs.iter().map(|p| { let (t, k) = p.split_once('=').expect("theme=key"); PackKey { theme: t.into(), key: k.into() } }).collect();
            let themes = keys.iter().map(|k| k.theme.clone()).collect();
            let l = pack_licence(id, holder, themes, keys, issued.parse().expect("date"));
            println!("{}", sign(&l, &seed_from(seed)));
        }
        _ => {
            eprintln!("usage: see the top of moth-core/examples/theme_tool.rs");
            std::process::exit(2);
        }
    }
}
