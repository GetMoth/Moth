//! The only places cover art may be fetched from. One list, one function: every request the cover
//! cache makes and every redirect it follows is checked here first. Matching is on the exact host
//! (a name a person would have to be tricked into trusting, such as `lutris.net.evil.example`, is
//! not on the list), except Epic, whose listed domains also match any subdomain on a dot boundary;
//! over https, with no credentials in the address.

use url::Url;

/// GOG: the product API, the GamesDB, and the image hosts they point at.
pub const GOG_HOSTS: [&str; 8] = [
    "api.gog.com",
    "gamesdb.gog.com",
    "images.gog.com",
    "images-1.gog.com",
    "images-2.gog.com",
    "images-3.gog.com",
    "images-4.gog.com",
    "images.gog-statics.com",
];

/// Lutris.net's public game database serves its own images.
pub const LUTRIS_HOSTS: [&str; 2] = ["lutris.net", "www.lutris.net"];

/// SteamGridDB: the v2 API (the only host the person's key is ever sent to) and its image CDNs.
pub const SGDB_API_HOST: &str = "www.steamgriddb.com";
pub const SGDB_HOSTS: [&str; 3] = [SGDB_API_HOST, "cdn2.steamgriddb.com", "cdn.steamgriddb.com"];

/// Steam's art CDN (the cover cache has always used it), the CDN newer games' hashed art lives on, and the
/// store API that names those hashed addresses.
pub const STEAM_HOSTS: [&str; 3] = ["cdn.cloudflare.steamstatic.com", "shared.akamai.steamstatic.com", "api.steampowered.com"];

/// libretro-thumbnails: box art for emulated games.
pub const LIBRETRO_HOSTS: [&str; 1] = ["thumbnails.libretro.com"];

/// The image hosts the store connectors' own answers name (`connector_art`): PlayStation's play history,
/// Xbox's title history (both of its hosts), itch.io's owned keys and Nintendo's daily summaries.
pub const CONNECTOR_HOSTS: [&str; 5] = ["image.api.playstation.com", "store-images.s-microsoft.com", "images-eds-ssl.xboxlive.com", "img.itch.zone", "cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.nintendo.com"];

/// Epic's image hosts change names often, so these are domains: the domain itself and any
/// subdomain of it (matched on a dot boundary, so `evilepicgames.com` does not pass).
pub const EPIC_DOMAINS: [&str; 3] = ["epicgames.com", "unrealengine.com", "epicgamescdn.com"];

fn is_epic_host(host: &str) -> bool {
    EPIC_DOMAINS.iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.') && rest.len() > 1))
}

pub fn is_allowed_host(host: &str) -> bool {
    [GOG_HOSTS.as_slice(), LUTRIS_HOSTS.as_slice(), SGDB_HOSTS.as_slice(), STEAM_HOSTS.as_slice(), LIBRETRO_HOSTS.as_slice(), CONNECTOR_HOSTS.as_slice()].concat().contains(&host) || is_epic_host(host)
}

/// True only for an https address on a listed host, on the default port, with no user or password.
pub fn is_allowed_art_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else { return false };
    parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && matches!(parsed.port(), None | Some(443))
        && parsed.host_str().is_some_and(is_allowed_host)
}

/// A protocol-relative or site-relative address from a store response, made absolute against
/// `origin`; anything else that is not already https is left as it is (and then fails the check).
pub fn absolute(origin: &str, address: &str) -> String {
    let address = address.trim();
    if let Some(rest) = address.strip_prefix("//") {
        format!("https://{rest}")
    } else if address.starts_with('/') {
        format!("{origin}{address}")
    } else {
        address.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_https_addresses_pass() {
        for ok in [
            "https://api.gog.com/products/1?expand=images",
            "https://gamesdb.gog.com/platforms/gog/external_releases/1",
            "https://images.gog-statics.com/abc_glx_vertical_cover.jpg",
            "https://images-4.gog.com/abc.jpg",
            "https://lutris.net/api/games?search=hades",
            "https://lutris.net/media/games/coverart/hades.jpg",
            "https://LUTRIS.NET/x.jpg",
            "https://cdn.cloudflare.steamstatic.com/steam/apps/1/library_600x900.jpg",
            "https://cdn1.epicgames.com/offer/x/y.jpg",
            "https://cdn2.unrealengine.com/z.png",
            "https://epic-games-catalog.epicgamescdn.com/a/b.jpg",
            "https://download.epicgames.com/x.jpg",
            "https://CDN1.EpicGames.com/x.jpg",
            "https://lutris.net:443/x",
            "https://www.steamgriddb.com/api/v2/grids/game/1",
            "https://cdn2.steamgriddb.com/grid/a.png",
        ] {
            assert!(is_allowed_art_url(ok), "{ok}");
        }
    }

    #[test]
    fn look_alikes_and_other_schemes_are_refused() {
        for bad in [
            "http://lutris.net/api/games",
            "https://lutris.net.evil.example/x.jpg",
            "https://evil.example/lutris.net/x.jpg",
            "https://evil.example/?u=https://lutris.net/",
            "https://lutris.net@evil.example/x.jpg",
            "https://evil.example@lutris.net/x.jpg",
            "https://user:pw@lutris.net/x.jpg",
            "https://notlutris.net/x.jpg",
            "https://xn--lutrs-bua.net/x.jpg",
            "https://lutris.net./x.jpg",
            "https://lutris.net:8443/x.jpg",
            "https://evilepicgames.com/x.jpg",
            "https://epicgames.com.evil.example/x.jpg",
            "https://notunrealengine.com/x.jpg",
            "https://epicgames.com.cn/x.jpg",
            "http://cdn1.epicgames.com/offer/x/y.jpg",
            "https://steamgriddb.com/x.png",
            "https://cdn3.steamgriddb.com/x.png",
            "https://steamgriddb.com.evil.example/x.png",
            "https://gog.com/x.jpg",
            "https://cdn.gog.com/x.jpg",
            "https://images.gog.com.evil.example/x.jpg",
            "https://127.0.0.1/x.jpg",
            "https://[::1]/x.jpg",
            "ftp://lutris.net/x.jpg",
            "file:///etc/passwd",
            "data:image/png;base64,AAAA",
            "//lutris.net/x.jpg",
            "lutris.net/x.jpg",
            "",
        ] {
            assert!(!is_allowed_art_url(bad), "{bad}");
        }
    }

    #[test]
    fn the_connector_image_hosts_pass_exactly_and_nothing_near_them_does() {
        for ok in [
            "https://image.api.playstation.com/vulcan/ap/rnd/a.png",
            "https://store-images.s-microsoft.com/image/apps.1.2",
            "https://images-eds-ssl.xboxlive.com/image?url=abc&format=png",
            "https://img.itch.zone/aW1n/315x250%23c/a.png",
            "https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.nintendo.com/1/abc",
        ] {
            assert!(is_allowed_art_url(ok), "{ok}");
        }
        for bad in [
            "http://image.api.playstation.com/a.png",
            "https://api.playstation.com/a.png",
            "https://image.api.playstation.com.evil.example/a.png",
            "https://evil.store-images.s-microsoft.com/a",
            "https://itch.zone/a.png",
            "https://img.itch.zone.evil.example/a.png",
            "https://cdn-image-other.baas.nintendo.com/1/abc",
            "https://baas.nintendo.com/1/abc",
        ] {
            assert!(!is_allowed_art_url(bad), "{bad}");
        }
    }

    #[test]
    fn relative_addresses_become_https_and_still_face_the_list() {
        assert_eq!(absolute("https://lutris.net", "//images-4.gog.com/a.jpg"), "https://images-4.gog.com/a.jpg");
        assert_eq!(absolute("https://lutris.net", "/media/a.jpg"), "https://lutris.net/media/a.jpg");
        assert_eq!(absolute("https://lutris.net", " https://lutris.net/a.jpg "), "https://lutris.net/a.jpg");
        assert!(!is_allowed_art_url(&absolute("https://lutris.net", "//evil.example/a.jpg")));
        assert!(is_allowed_art_url(&absolute("https://lutris.net", "/media/a.jpg")));
    }
}
