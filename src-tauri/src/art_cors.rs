//! Which web origins may read cover images served over `art://` with CORS (the share-image canvas
//! needs it). Only the app's own pages: a remote login page must not be able to read the covers.
//! See src-tauri/README.md "Cover cache and sharing".

/// The app's own origins in a release build (per platform: `tauri://localhost` on macOS/Linux,
/// `http(s)://tauri.localhost` on Windows/Android).
const APP_ORIGINS: [&str; 3] = ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"];
/// Vite's dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://127.0.0.1:1420";

/// The value for `Access-Control-Allow-Origin`: the request's `Origin` when it is one of the app's
/// own, otherwise none (the header is left out). Never `*`.
pub fn allowed_origin(origin: Option<&str>, debug: bool) -> Option<&str> {
    let origin = origin?;
    (APP_ORIGINS.contains(&origin) || (debug && origin == DEV_ORIGIN)).then_some(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_origins_are_echoed() {
        for ok in ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"] {
            assert_eq!(allowed_origin(Some(ok), false), Some(ok));
            assert_eq!(allowed_origin(Some(ok), true), Some(ok));
        }
        for bad in ["https://www.epicgames.com", "https://accounts.google.com", "null", "", "*", "http://tauri.localhost:8080", "https://tauri.localhost.evil.test", "http://evil.test/tauri://localhost", "tauri://localhost.evil.test", "HTTP://TAURI.LOCALHOST"] {
            assert_eq!(allowed_origin(Some(bad), true), None, "{bad}");
        }
        assert_eq!(allowed_origin(None, true), None);
    }

    #[test]
    fn the_dev_server_is_allowed_only_in_a_debug_build() {
        assert_eq!(allowed_origin(Some("http://127.0.0.1:1420"), true), Some("http://127.0.0.1:1420"));
        assert_eq!(allowed_origin(Some("http://127.0.0.1:1420"), false), None);
        assert_eq!(allowed_origin(Some("http://127.0.0.1:1421"), true), None);
        assert_eq!(allowed_origin(Some("http://localhost:1420"), true), None);
    }
}
