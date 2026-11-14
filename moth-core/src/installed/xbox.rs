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
    fn a_folder_is_a_game_named_by_its_manifest_or_its_own_name() {
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", Some(CONFIG)).unwrap().name, "Forza Horizon & Friends");
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", None).unwrap().name, "Grounded");
        assert_eq!(game("Grounded", r"C:\XboxGames\Grounded", Some("<broken")).unwrap().name, "Grounded");
        assert!(game("GameSave", "x", None).is_none() && game("", "x", None).is_none() && game(".hidden", "x", None).is_none());
    }
}
