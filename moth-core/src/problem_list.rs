use serde::Serialize;

use crate::connector_state::relative_age;
use crate::dateutil::try_parse_dt;
use crate::error_catalog::{ActionId, CatalogKind};
use crate::i18n::{tr, tr_with, Lang};
use crate::problem_report::{self as pr, ProblemKind, ProblemRecord};

const TITLE_CHARS: usize = 120;
/// How long a fixed problem stays in the list so the person sees the teal "Fixed" before it leaves.
pub const FIXED_STAYS_SECS: i64 = 10;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProblemRow {
    pub id: String,
    pub icon: String,
    pub title: String,
    pub seen: String,
    pub cause: Option<String>,
    pub fixes: Vec<String>,
    pub action: Option<ActionId>,
    pub action_label: Option<String>,
    pub send_link: Option<String>,
    pub catalog: Option<CatalogKind>,
    pub fixed: bool,
    pub count: u32,
    pub last_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProblemsView {
    pub heading: String,
    pub subtitle: String,
    pub empty: String,
    pub send_cta: String,
    pub fixed_label: String,
    pub try_heading: String,
    pub rows: Vec<ProblemRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RepairBanner {
    pub title: String,
    pub body: String,
    pub send_cta: String,
    pub dismiss_cta: String,
    pub more_cta: String,
}

pub fn repair_banner(lang: Lang) -> RepairBanner {
    let e = CatalogKind::SyncPausedForRepair.entry_in(lang);
    RepairBanner { title: e.title, body: e.banner, send_cta: ActionId::SendReport.label_in(lang), dismiss_cta: tr(lang, "Dismiss"), more_cta: tr(lang, "More") }
}

fn icon(kind: Option<CatalogKind>) -> &'static str {
    match kind {
        Some(CatalogKind::UnreadableChunk | CatalogKind::SyncFileUnreadable) => "file-x",
        Some(CatalogKind::SyncPausedForRepair) => "pause-circle",
        Some(CatalogKind::SecretStoreLocked) => "lock-key",
        Some(CatalogKind::SyncFolderMissing | CatalogKind::SyncFolderReadOnly) => "folder-simple",
        Some(CatalogKind::DriveSignInExpired) => "cloud",
        Some(CatalogKind::LanDeviceUnreachable) => "wifi-slash",
        Some(CatalogKind::StoreLoginExpired) => "key",
        Some(CatalogKind::DiskFull) => "hard-drives",
        Some(CatalogKind::DatabaseLocked) => "database",
        Some(CatalogKind::ClockOutOfStep) => "clock",
        None => "info",
    }
}

fn plain_title(lang: Lang, kind: ProblemKind, message: &str) -> String {
    let first = message.lines().next().unwrap_or("").trim();
    let label = tr(lang, kind.label());
    let text = if first.is_empty() { label.as_str() } else { first };
    if text.chars().count() <= TITLE_CHARS {
        return text.to_string();
    }
    let mut out: String = text.chars().take(TITLE_CHARS).collect();
    out.push('…');
    out
}

fn age(lang: Lang, last_at: &str, now: &str) -> String {
    match (try_parse_dt(last_at), try_parse_dt(now)) {
        (Some(then), Some(now)) => tr_with(lang, "Last seen {}", &[&relative_age(lang, (now - then).num_seconds())]),
        _ => tr(lang, "Last seen recently"),
    }
}

fn fixed_recently(r: &ProblemRecord, now: &str) -> Option<bool> {
    let Some(at) = r.fixed_at.as_deref() else { return Some(false) };
    let (then, now) = (try_parse_dt(at)?, try_parse_dt(now)?);
    ((now - then).num_seconds() <= FIXED_STAYS_SECS).then_some(true)
}

fn row(lang: Lang, r: &ProblemRecord, now: &str) -> Option<ProblemRow> {
    let fixed = fixed_recently(r, now)?;
    let id = pr::signature(r.kind, &r.message);
    let seen = age(lang, &r.last_at, now);
    Some(match r.catalog {
        Some(kind) => {
            let subject = r.detail.as_deref().and_then(|d| kind.subject_from_detail(d));
            let e = kind.entry_for_in(lang, subject.as_deref());
            let send_link = (e.action != Some(ActionId::SendReport)).then(|| ActionId::SendReport.label_in(lang));
            ProblemRow {
                id,
                icon: icon(Some(kind)).into(),
                title: e.title,
                seen,
                cause: Some(e.cause),
                fixes: e.fixes,
                action: e.action,
                action_label: e.action.map(|a| a.label_in(lang)),
                send_link,
                catalog: Some(kind),
                fixed,
                count: r.count,
                last_at: r.last_at.clone(),
            }
        }
        None => ProblemRow {
            id,
            icon: icon(None).into(),
            title: plain_title(lang, r.kind, &r.message),
            seen,
            cause: None,
            fixes: vec![],
            action: Some(ActionId::SendReport),
            action_label: Some(ActionId::SendReport.label_in(lang)),
            send_link: None,
            catalog: None,
            fixed,
            count: r.count,
            last_at: r.last_at.clone(),
        },
    })
}

pub fn problems_view(lang: Lang, list: &[ProblemRecord], since: &str, now: &str) -> ProblemsView {
    ProblemsView {
        heading: tr(lang, "Things Moth noticed"),
        subtitle: tr(lang, "Problems Moth ran into, newest first, each with something to try."),
        empty: tr(lang, "Nothing to fix."),
        send_cta: ActionId::SendReport.label_in(lang),
        fixed_label: tr(lang, "Fixed"),
        try_heading: tr(lang, "What to try"),
        rows: pr::since(list, since).into_iter().filter_map(|r| row(lang, r, now)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-10-15T14:00:00Z";

    fn list() -> Vec<ProblemRecord> {
        let mut l = vec![];
        pr::add(&mut l, ProblemKind::Frontend, "Unhandled rejection: boom", None, "0.1.0", "2026-10-15T10:00:00Z");
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::UnreadableChunk, Some("events 1 to 4"), "0.1.0", "2026-10-15T11:00:00Z");
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::UnreadableChunk, Some("events 5 to 9"), "0.1.0", "2026-10-15T12:00:00Z");
        l
    }

    #[test]
    fn a_catalog_problem_shows_the_catalog_title_cause_and_fix_once_with_its_count() {
        let v = problems_view(Lang::English, &list(), "2026-10-01T00:00:00Z", NOW);
        assert_eq!(v.rows.len(), 2);
        let chunk = &v.rows[0];
        assert_eq!(chunk.count, 2);
        assert_eq!(chunk.catalog, Some(CatalogKind::UnreadableChunk));
        let e = CatalogKind::UnreadableChunk.entry();
        assert_eq!((chunk.title.as_str(), chunk.cause.as_deref(), chunk.fixes.clone()), (e.title.as_str(), Some(e.cause.as_str()), e.fixes));
        assert_eq!(chunk.action_label.as_deref(), Some("Open sync settings"));
        assert_eq!(chunk.send_link.as_deref(), Some("Send a report"));
        assert_eq!((chunk.seen.as_str(), chunk.icon.as_str(), chunk.fixed), ("Last seen 2 h ago", "file-x", false));
    }

    #[test]
    fn a_problem_without_a_catalog_kind_keeps_its_message_and_offers_a_report() {
        let v = problems_view(Lang::English, &list(), "2026-10-01T00:00:00Z", NOW);
        let other = &v.rows[1];
        assert_eq!(other.title, "Unhandled rejection: boom");
        assert_eq!((other.cause.clone(), other.action, other.send_link.clone()), (None, Some(ActionId::SendReport), None));
        assert_eq!(other.seen, "Last seen 4 h ago");
    }

    #[test]
    fn old_problems_are_left_out() {
        assert!(problems_view(Lang::English, &list(), "2026-11-01T00:00:00Z", "2026-11-02T00:00:00Z").rows.is_empty());
    }

    #[test]
    fn a_report_row_has_no_second_report_link() {
        let mut l = vec![];
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::SyncPausedForRepair, None, "0.1.0", "2026-10-15T13:59:00Z");
        let row = &problems_view(Lang::English, &l, "2026-10-01T00:00:00Z", NOW).rows[0];
        assert_eq!((row.action, row.send_link.clone()), (Some(ActionId::SendReport), None));
        assert_eq!(row.fixes.len(), 2);
    }

    #[test]
    fn a_store_login_row_names_the_store_from_the_detail() {
        let mut l = vec![];
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::StoreLoginExpired, Some("epic sync failed: sign in again"), "0.1.0", "2026-10-15T13:59:00Z");
        let row = &problems_view(Lang::English, &l, "2026-10-01T00:00:00Z", NOW).rows[0];
        assert_eq!(row.title, "Your Epic login ran out");
        assert_eq!(row.fixes, vec!["Reconnect Epic.".to_string()]);
    }

    #[test]
    fn a_fixed_problem_shows_for_ten_seconds_then_leaves_and_a_recurrence_brings_it_back() {
        let mut l = list();
        assert!(pr::mark_fixed(&mut l, CatalogKind::UnreadableChunk, None, "2026-10-15T13:59:58Z"));
        let v = problems_view(Lang::English, &l, "2026-10-01T00:00:00Z", NOW);
        assert_eq!(v.rows.iter().filter(|r| r.fixed).count(), 1);
        assert_eq!(problems_view(Lang::English, &l, "2026-10-01T00:00:00Z", "2026-10-15T14:00:30Z").rows.len(), 1);
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::UnreadableChunk, None, "0.1.0", "2026-10-15T14:05:00Z");
        let again = problems_view(Lang::English, &l, "2026-10-01T00:00:00Z", "2026-10-15T14:05:01Z");
        assert!(again.rows.iter().all(|r| !r.fixed) && again.rows.len() == 2);
        assert!(!pr::mark_fixed(&mut l, CatalogKind::DiskFull, None, NOW));
    }

    #[test]
    fn one_store_working_again_does_not_clear_another_stores_problem() {
        let mut l = vec![];
        pr::add_catalog(&mut l, ProblemKind::Sync, CatalogKind::StoreLoginExpired, Some("epic sync failed: x"), "0.1.0", "2026-10-15T13:00:00Z");
        assert!(!pr::mark_fixed(&mut l, CatalogKind::StoreLoginExpired, Some("steam"), NOW));
        assert!(pr::mark_fixed(&mut l, CatalogKind::StoreLoginExpired, Some("epic"), NOW));
    }

    #[test]
    fn the_view_wording_follows_frame_1f() {
        let v = problems_view(Lang::English, &[], "2026-10-01T00:00:00Z", NOW);
        assert_eq!((v.heading.as_str(), v.empty.as_str(), v.fixed_label.as_str(), v.try_heading.as_str()), ("Things Moth noticed", "Nothing to fix.", "Fixed", "What to try"));
        assert_eq!(v.subtitle, "Problems Moth ran into, newest first, each with something to try.");
    }

    #[test]
    fn every_catalog_kind_has_a_cream_icon_name() {
        for kind in crate::error_catalog::ALL {
            assert!(!icon(Some(kind)).is_empty());
        }
    }

    #[test]
    fn the_banner_uses_the_owners_wording() {
        let b = repair_banner(Lang::English);
        assert_eq!(b.title, "Sync is paused");
        assert_eq!(b.body, "Moth found data that doesn't add up, so it stopped syncing to protect your library. Your games and sessions are safe, and you can keep using the app.");
        assert_eq!((b.send_cta.as_str(), b.dismiss_cta.as_str(), b.more_cta.as_str()), ("Send a report", "Dismiss", "More"));
    }
}
