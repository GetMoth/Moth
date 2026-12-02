//! Xbox app / Microsoft Store installs: each game is a folder under `<drive>:\XboxGames\`, with the
//! package files in `Content\`. Games are matched to the Library by name.

use super::{Found, Source};

const MAX_CONFIG_BYTES: usize = 512 * 1024;

/// The title in `MicrosoftGame.config` (`<ShellVisuals DefaultDisplayName="...">`) or the display
/// name in `appxmanifest.xml`. Values that point at a resource string (`ms-resource:`) are skipped.
pub fn display_name(config: &str) -> Option<String> {
    if config.len() > MAX_CONFIG_BYTES {
        return None;
    }
    attribute(config, "DefaultDisplayName").or_else(|| element(config, "DisplayName"))
}

fn usable(value: &str) -> Option<String> {
    let v = unescape(value.trim());
    (!v.is_empty() && !v.starts_with("ms-resource:")).then_some(v)
}

fn attribute(text: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(at) = text[from..].find(name) {
        let rest = &text[from + at + name.len()..];
        from += at + name.len();
        let Some(rest) = rest.trim_start().strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = rest[1..].split(quote).next()?;
        if let Some(v) = usable(value) {
            return Some(v);
        }
    }
    None
}

fn element(text: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{name}>"))?;
    usable(&text[start..start + end])
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&apos;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&#8482;", "™").replace("&#174;", "®")
}

/// A config read while the Xbox app rewrites it: empty, or an XML document whose root element has not
/// closed yet (a trailing comment is allowed). Text this cannot follow as XML (another encoding, no
/// root tag) is not called cut off, so it keeps naming the game by its folder at every scan.
pub fn cut_off(config: &str) -> bool {
    let text = config.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return true;
    }
    if !text.starts_with('<') || text.contains('\0') {
        return false;
    }
    let Some((root, open_end)) = root_tag(text) else { return true };
    if root.is_empty() {
        return true;
    }
    if !root.chars().all(|c| c.is_alphanumeric() || matches!(c, ':' | '_' | '-' | '.')) {
        return false;
    }
    let text = without_trailing_comments(text);
    let self_closed = open_end.is_some_and(|end| end + 1 == text.len() && text[..end].ends_with('/'));
    !(self_closed || closes_with(text, root))
}

/// The root element's name and where its opening tag ends (`None` when it has not ended), after any
/// `<?xml ...?>`, comment or doctype.
fn root_tag(text: &str) -> Option<(&str, Option<usize>)> {
    let mut from = 0;
    while let Some(at) = text[from..].find('<') {
        let start = from + at + 1;
        let rest = &text[start..];
        if rest.starts_with('?') || rest.starts_with('!') {
            from = start;
            continue;
        }
        let name_len = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(rest.len());
        return Some((&rest[..name_len], rest.find('>').map(|end| start + end)));
    }
    None
}

fn without_trailing_comments(text: &str) -> &str {
    let mut text = text;
    while text.ends_with("-->") {
        let Some(at) = text.rfind("<!--") else { break };
        text = text[..at].trim_end();
    }
    text
}

fn closes_with(text: &str, root: &str) -> bool {
    let Some(body) = text.strip_suffix('>') else { return false };
    body.rfind("</").is_some_and(|at| body[at + 2..].trim() == root)
}

/// A game folder as an install: the manifest's name when it has one, else the folder's.
pub fn game(folder_name: &str, path: &str, config: Option<&str>) -> Option<Found> {
    let folder = folder_name.trim();
    if folder.is_empty() || folder.starts_with('.') || folder.eq_ignore_ascii_case("GameSave") || folder.eq_ignore_ascii_case("Content") {
        return None;
    }
    let name = config.and_then(display_name).unwrap_or_else(|| folder.to_string());
    Some(Found::named(Source::Xbox, name, Some(path.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Microsoft.Limitless" Publisher="CN=Microsoft" Version="1.0.0.0"/>
  <ShellVisuals DefaultDisplayName="Forza Horizon &amp; Friends" PublisherDisplayName="Playground" />
</Game>"#;

    #[test]
    fn the_shell_title_is_the_name() {
        assert_eq!(display_name(CONFIG).as_deref(), Some("Forza Horizon & Friends"));
    }

    #[test]
    fn appx_manifests_work_and_resource_strings_are_skipped() {
        let appx = "<Package><Properties><DisplayName>Grounded</DisplayName></Properties></Package>";
        assert_eq!(display_name(appx).as_deref(), Some("Grounded"));
        assert_eq!(display_name("<Properties><DisplayName>ms-resource:AppName</DisplayName></Properties>"), None);
        assert_eq!(display_name(r#"<ShellVisuals DefaultDisplayName="ms-resource:Title"/>"#), None);
        assert_eq!(display_name("<<<"), None);
        assert_eq!(display_name(&"x".repeat(MAX_CONFIG_BYTES + 1)), None);
    }

    #[test]
    fn a_config_cut_off_anywhere_before_its_root_closes_is_cut_off_and_a_whole_one_is_not() {
        let appx = "\u{feff}<?xml version=\"1.0\"?>\n<Package xmlns=\"x\"><Properties><DisplayName>ms-resource:Name</DisplayName></Properties></Package>\n<!-- signed -->\n";
        for (whole, closed_at) in [(CONFIG, CONFIG.find("</Game>").unwrap() + 7), (appx, appx.find("</Package>").unwrap() + 10), ("<Game/>", 7), (r#"<Game configVersion="1" />"#, 26)] {
            assert!(!cut_off(whole), "{whole:?}");
            for end in (0..closed_at).filter(|&end| whole.is_char_boundary(end)) {
                assert!(cut_off(&whole[..end]), "{:?}", &whole[..end]);
            }
        }
        assert!(cut_off("") && cut_off("  \n"), "emptied by the rewrite");
        assert!(!cut_off("not xml at all") && !cut_off("<<<"), "not followable as XML: the folder name, as before");
        let utf16: String = String::from_utf8_lossy(&"<Game></Game>".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()).into_owned();
        assert!(!cut_off(&utf16), "another encoding is not a cut-off file");
        assert!(!cut_off(&format!("<Game>{}</Game >", "x".repeat(10))));
    }

    #[test]
    fn a_folder_is_a_game_named_by_its_manifest_or_its_own_name() {
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", Some(CONFIG)).unwrap().name, "Forza Horizon & Friends");
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", None).unwrap().name, "Grounded");
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", Some("<broken")).unwrap().name, "Grounded");
        assert!(game("GameSave", "x", None).is_none() && game("", "x", None).is_none() && game(".hidden", "x", None).is_none());
    }
}
