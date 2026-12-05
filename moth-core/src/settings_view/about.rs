use serde::Serialize;

use super::{head, SectionHead, Tone};
use crate::build_stamp::{self, BuildStamp};
use crate::i18n::{tr, tr_with, Lang};

pub const REPO_URL: &str = concat!("https://github.com/", crate::public_repo!());
pub const UPDATE_COMMAND: &str = "moth-update";
pub const ROLLBACK_COMMAND: &str = "nix profile rollback";

/// What the About section needs: the build's stamp and the repo's current commit, if it could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutIn {
    pub version: String,
    pub build: BuildStamp,
    /// The full commit the checkout's HEAD points at; `None` when no checkout can be read here.
    pub repo_head: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum UpdateKind {
    UpToDate,
    Newer,
    Local,
    Unavailable,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpdateStatus {
    pub kind: UpdateKind,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AboutRow {
    pub id: String,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AboutLink {
    pub id: String,
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AboutSection {
    pub head: SectionHead,
    /// "Moth 0.3.2".
    pub headline: String,
    /// "Installed 14 Oct 2026. Search now matches stores and shelves too." (the second sentence when the build has notes).
    pub installed_line: String,
    pub whats_new_label: String,
    /// This build's own release notes (`release-notes/<version>.json`, compiled in), for "What's new in this version";
    /// none when the build carries no notes.
    pub notes: Option<crate::update::ReleaseNotes>,
    pub links: Vec<AboutLink>,
    pub rows: Vec<AboutRow>,
    pub status: UpdateStatus,
    pub command_label: String,
    pub command: String,
    pub copy_cta: String,
    pub copied: String,
    pub rollback_label: String,
    pub rollback_command: String,
}

/// Whether the repo has moved past the build, from the two commits alone.
pub fn decide(lang: Lang, build: &BuildStamp, repo_head: Option<&str>) -> UpdateStatus {
    let status = |kind, tone, text: String| UpdateStatus { kind, text, tone };
    let unavailable = || status(UpdateKind::Unavailable, Tone::Plain, tr(lang, "Update status unavailable here"));
    let (Some(built), Some(head)) = (build.commit.as_deref(), repo_head) else { return unavailable() };
    if !build_stamp::is_sha(head) {
        return unavailable();
    }
    if !build_stamp::same_commit(built, head) {
        return status(
            UpdateKind::Newer,
            Tone::Late,
            tr_with(lang, "The repo has newer commits ({} \u{2192} {})", &[build_stamp::short_sha(built), build_stamp::short_sha(head)]),
        );
    }
    if build.dirty {
        return status(UpdateKind::Local, Tone::Late, tr_with(lang, "Built from local changes. Run `{}` to update.", &[UPDATE_COMMAND]));
    }
    status(UpdateKind::UpToDate, Tone::Good, tr(lang, "This is the latest version"))
}

pub(super) fn about(lang: Lang, input: &AboutIn) -> AboutSection {
    let row = |id: &str, label: &str, value: String| AboutRow { id: id.into(), label: tr(lang, label), value };
    let notes = crate::update::embedded_notes(&input.version);
    let summary = notes.as_ref().map(|n| n.summary.clone());
    let date = build_stamp::date_label(&input.build);
    let installed_line = [(date != "not recorded").then(|| tr_with(lang, "Installed {}.", &[&date])), summary].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let link = |id: &str, label: &str, path: &str| AboutLink { id: id.into(), label: tr(lang, label), url: format!("{REPO_URL}{path}") };
    AboutSection {
        headline: format!("Moth {}", input.version),
        installed_line,
        whats_new_label: tr(lang, "What's new in this version"),
        notes,
        links: vec![link("licence", "Licence", "/blob/main/LICENSE"), link("open_source", "Open-source licences", "/blob/main/THIRD_PARTY_NOTICES.md"), link("source", "Source code", "")],
        head: head(lang, "about", "About", "Which build this is."),
        rows: vec![
            row("version", "Version", input.version.clone()),
            row("build", "Build", build_stamp::label(&input.build)),
            row("built", "Built on", build_stamp::date_label(&input.build)),
        ],
        status: decide(lang, &input.build, input.repo_head.as_deref()),
        command_label: tr(lang, "Update command"),
        command: UPDATE_COMMAND.into(),
        copy_cta: tr(lang, "Copy command"),
        copied: tr(lang, "Copied. Paste it in a terminal, then restart Moth."),
        rollback_label: tr(lang, "Rollback"),
        rollback_command: ROLLBACK_COMMAND.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_about_frame_reads_the_version_the_install_date_and_the_three_links() {
        let a = about(Lang::English, &AboutIn { version: "0.1.0".into(), build: build_stamp::parse(None, Some("0"), Some("20261014093000")), repo_head: None });
        assert_eq!(a.headline, "Moth 0.1.0");
        assert!(a.installed_line.starts_with("Installed 14 Oct 2026."), "{}", a.installed_line);
        assert_eq!(a.links.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Licence", "Open-source licences", "Source code"]);
        assert!(a.links.iter().all(|l| l.url.starts_with("https://github.com/")));
        assert_eq!(a.notes.as_ref().map(|n| n.version.as_str()), Some("0.1.0"), "this build's own notes, whatever a newer manifest says");
        let none = about(Lang::English, &AboutIn { version: "9.9.9".into(), build: build_stamp::parse(None, None, None), repo_head: None });
        assert_eq!(none.installed_line, "");
        assert!(none.notes.is_none());
    }

    #[test]
    fn every_about_link_to_a_repo_file_names_a_file_that_exists() {
        let a = about(Lang::English, &AboutIn { version: "0.1.0".into(), build: build_stamp::parse(None, None, None), repo_head: None });
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let files: Vec<&str> = a.links.iter().filter_map(|l| l.url.split_once("/blob/main/").map(|(_, f)| f)).collect();
        assert_eq!(files, ["LICENSE", "THIRD_PARTY_NOTICES.md"]);
        assert_eq!(REPO_URL, "https://github.com/GetMoth/Moth");
        assert!(a.links.iter().all(|l| l.url.starts_with("https://github.com/GetMoth/Moth")), "every About link points at the public repo");
        for f in files {
            assert!(root.join(f).is_file(), "About links to {f}, which is not in the repo");
        }
    }
}
