//! The manifest `scripts/release_manifest.mjs` writes for a release (its test keeps this fixture equal to
//! the script's output) is one the app accepts.

use moth_core::update::{parse_manifest, pick, InstallKind};

#[test]
fn the_release_workflow_manifest_parses() {
    let m = parse_manifest(include_str!("../testdata/update_manifest_release.json")).expect("the app reads the release manifest");
    assert_eq!(m.version, "1.2.0");
    assert_eq!(m.notes.version, m.version);
    assert!(m.disabled_connectors.is_empty() && m.min_sync_version.is_none(), "pauses and the sync floor live on the main list only");
    for kind in [InstallKind::WindowsExe, InstallKind::AppImage, InstallKind::Deb] {
        let a = pick(&m, kind).unwrap_or_else(|| panic!("no {kind:?} asset"));
        assert!(a.url.starts_with("https://github.com/") && a.sha256.len() == 64 && a.size > 0);
    }
    assert!(pick(&m, InstallKind::Apk).is_none());
}
