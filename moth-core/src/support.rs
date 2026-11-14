//! Support Moth: one link, `SUPPORT_URL`. Empty until the seller account is
//! approved; while it is empty `link()` is `None` and no entry points to it.
//! Android builds never have one (store rules: no purchase links in the app).

pub const SUPPORT_URL: &str = "";

/// The address to open: set and a plain `https://` address with no spaces or control characters.
pub fn link_in(url: &str) -> Option<&str> {
    let url = url.trim();
    (url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(url)
}

pub fn link() -> Option<&'static str> {
    if cfg!(target_os = "android") {
        return None;
    }
    link_in(SUPPORT_URL)
}

pub fn available() -> bool {
    link().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_https_address_is_a_link() {
        assert_eq!(link_in(" https://example.com/moth "), Some("https://example.com/moth"));
        for url in ["", "   ", "http://example.com", "javascript:alert(1)", "https://a b", "https://a\n.b", "ftp://x", "example.com"] {
            assert_eq!(link_in(url), None, "{url:?}");
        }
    }

    #[test]
    fn the_shipped_address_is_empty_until_the_seller_is_approved() {
        assert_eq!(SUPPORT_URL, "");
        assert!(!available());
    }
}
