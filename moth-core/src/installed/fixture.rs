//! Writes the installed-games scenes the dev fixture serves (app/src/api/fixtures/settings).

use std::fs;
use std::path::PathBuf;

use super::copy::{installed_view, scan_summary, ScanIn, ViewIn};
use super::Source;

fn write(name: &str, value: &impl serde::Serialize) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/settings");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_string(value).unwrap() + "\n").unwrap();
}

#[test]
fn write_installed_scenes() {
    let by_source = [(Source::Steam, 24), (Source::Heroic, 5), (Source::Folder, 2)];
    let folders = ["/home/mira/Games".to_string(), "/mnt/games/Standalone".to_string()];
    write("installed-view", &installed_view(crate::i18n::Lang::English, &ViewIn { installed: 31, by_source: &by_source, minutes_since_scan: Some(3), folders: &folders }));
    write("installed-view-empty", &installed_view(crate::i18n::Lang::English, &ViewIn { installed: 0, by_source: &[], minutes_since_scan: None, folders: &[] }));
    write("scan-summary", &scan_summary(crate::i18n::Lang::English, &ScanIn { found: 33, matched_by_source: &by_source, unmatched: &["Proton Test Build".to_string(), "Old Prototype".to_string()], took_ms: 38 }));
}
