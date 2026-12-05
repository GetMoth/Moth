use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_with, Lang};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    UnreadableChunk,
    SyncPausedForRepair,
    SecretStoreLocked,
    SyncFolderMissing,
    SyncFolderReadOnly,
    DriveSignInExpired,
    LanDeviceUnreachable,
    StoreLoginExpired,
    DiskFull,
    DatabaseLocked,
    ClockOutOfStep,
    SyncFileUnreadable,
    /// A store's library answer came in a shape this version can't read (`store_answer`).
    StoreAnswerChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ActionId {
    Retry,
    OpenSyncSettings,
    ChooseFolder,
    Reconnect,
    SendReport,
}

impl ActionId {
    pub fn label_in(self, lang: Lang) -> String {
        tr(lang, self.label())
    }

    pub fn label(self) -> &'static str {
        match self {
            ActionId::Retry => "Retry",
            ActionId::OpenSyncSettings => "Open sync settings",
            ActionId::ChooseFolder => "Choose folder",
            ActionId::Reconnect => "Reconnect",
            ActionId::SendReport => "Send a report",
        }
    }
}

pub const ALL: [CatalogKind; 13] = [
    CatalogKind::UnreadableChunk,
    CatalogKind::SyncPausedForRepair,
    CatalogKind::SecretStoreLocked,
    CatalogKind::SyncFolderMissing,
    CatalogKind::SyncFolderReadOnly,
    CatalogKind::DriveSignInExpired,
    CatalogKind::LanDeviceUnreachable,
    CatalogKind::StoreLoginExpired,
    CatalogKind::DiskFull,
    CatalogKind::DatabaseLocked,
    CatalogKind::ClockOutOfStep,
    CatalogKind::SyncFileUnreadable,
    CatalogKind::StoreAnswerChanged,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CatalogEntry {
    pub kind: CatalogKind,
    pub title: String,
    pub cause: String,
    pub fixes: Vec<String>,
    pub action: Option<ActionId>,
    pub banner: String,
}

impl CatalogEntry {
    pub fn sentence(&self) -> String {
        self.sentence_in(Lang::English)
    }

    /// Title, cause and fix as one line, joined by a translated template so ja/zh get their own full stops.
    /// Every entry has exactly one fix (`every_entry_has_one_fix`).
    pub fn sentence_in(&self, lang: Lang) -> String {
        match self.fixes.first() {
            Some(fix) => tr_with(lang, "{}. {} {}", &[&self.title, &self.cause, fix]),
            None => tr_with(lang, "{}. {}", &[&self.title, &self.cause]),
        }
    }
}

fn locked_wording(lang: Lang, android: bool) -> (String, String) {
    if android {
        (tr(lang, "Secure storage locked"), tr(lang, "Unlock your phone, then retry."))
    } else {
        (tr(lang, "Keyring locked"), tr(lang, "Unlock your keyring, then retry."))
    }
}

impl CatalogKind {
    pub fn token(self) -> &'static str {
        match self {
            CatalogKind::UnreadableChunk => "unreadable_chunk",
            CatalogKind::SyncPausedForRepair => "sync_paused_for_repair",
            CatalogKind::SecretStoreLocked => "secret_store_locked",
            CatalogKind::SyncFolderMissing => "sync_folder_missing",
            CatalogKind::SyncFolderReadOnly => "sync_folder_read_only",
            CatalogKind::DriveSignInExpired => "drive_sign_in_expired",
            CatalogKind::LanDeviceUnreachable => "lan_device_unreachable",
            CatalogKind::StoreLoginExpired => "store_login_expired",
            CatalogKind::DiskFull => "disk_full",
            CatalogKind::DatabaseLocked => "database_locked",
            CatalogKind::ClockOutOfStep => "clock_out_of_step",
            CatalogKind::SyncFileUnreadable => "sync_file_unreadable",
            CatalogKind::StoreAnswerChanged => "store_answer_changed",
        }
    }

    pub fn default_step(self) -> &'static str {
        match self {
            CatalogKind::UnreadableChunk | CatalogKind::ClockOutOfStep | CatalogKind::SyncFileUnreadable => "import_chunk",
            CatalogKind::SyncPausedForRepair => "migration",
            CatalogKind::SecretStoreLocked => "open_secrets",
            CatalogKind::SyncFolderMissing | CatalogKind::SyncFolderReadOnly => "sync_folder",
            CatalogKind::DriveSignInExpired => "drive_sync",
            CatalogKind::LanDeviceUnreachable => "lan_sync",
            CatalogKind::StoreLoginExpired | CatalogKind::StoreAnswerChanged => "store_sync",
            CatalogKind::DiskFull => "write",
            CatalogKind::DatabaseLocked => "open_db",
        }
    }

    pub fn from_token(token: &str) -> Option<CatalogKind> {
        ALL.into_iter().find(|k| k.token() == token)
    }

    pub fn entry(self) -> CatalogEntry {
        self.entry_in(Lang::English)
    }

    pub fn entry_in(self, lang: Lang) -> CatalogEntry {
        self.entry_for_in(lang, None)
    }

    pub fn entry_for_in(self, lang: Lang, subject: Option<&str>) -> CatalogEntry {
        let subject = subject.map(str::trim).filter(|s| !s.is_empty());
        let (title, cause, fixes, action): (String, String, Vec<String>, Option<ActionId>) = match self {
            CatalogKind::UnreadableChunk => (
                tr(lang, "Can't read a sync file from another device"),
                tr(lang, "It may use a different sync code."),
                vec![tr(lang, "Use the same sync code on both.")],
                Some(ActionId::OpenSyncSettings),
            ),
            CatalogKind::SyncPausedForRepair => (
                tr(lang, "Sync paused"),
                tr(lang, "Moth found conflicting data and paused sync."),
                vec![tr(lang, "Send a report.")],
                Some(ActionId::SendReport),
            ),
            CatalogKind::SecretStoreLocked => {
                let (title, fix) = locked_wording(lang, cfg!(target_os = "android"));
                (title, tr(lang, "Moth can't read your saved sign-ins."), vec![fix], Some(ActionId::Retry))
            }
            CatalogKind::SyncFolderMissing => (
                tr(lang, "Sync folder not found"),
                tr(lang, "It was moved or its drive is disconnected."),
                vec![tr(lang, "Reconnect the drive or choose the folder again.")],
                Some(ActionId::ChooseFolder),
            ),
            CatalogKind::SyncFolderReadOnly => (
                tr(lang, "Can't write to the sync folder"),
                tr(lang, "It may be read-only."),
                vec![tr(lang, "Allow Moth to write there, or choose another folder.")],
                Some(ActionId::ChooseFolder),
            ),
            CatalogKind::DriveSignInExpired => (
                tr(lang, "Online storage sign-in expired"),
                tr(lang, "Sync stops until you sign in."),
                vec![tr(lang, "Sign in again.")],
                Some(ActionId::Reconnect),
            ),
            CatalogKind::LanDeviceUnreachable => (
                tr_with(lang, "Can't reach {}", &[&subject.map_or_else(|| tr(lang, "another device"), str::to_string)]),
                tr(lang, "It's off or on another network."),
                vec![tr(lang, "Turn it on or use the same Wi-Fi.")],
                Some(ActionId::OpenSyncSettings),
            ),
            CatalogKind::StoreLoginExpired => match subject {
                Some(store) => (tr_with(lang, "{} sign-in expired", &[store]), tr_with(lang, "Moth can't refresh {}.", &[store]), vec![tr_with(lang, "Reconnect {}.", &[store])], Some(ActionId::Reconnect)),
                None => (tr(lang, "Store sign-in expired"), tr(lang, "Moth can't refresh the store."), vec![tr(lang, "Reconnect the store.")], Some(ActionId::Reconnect)),
            },
            CatalogKind::DiskFull => (tr(lang, "Disk full"), tr(lang, "Moth can't save."), vec![tr(lang, "Free some space, then retry.")], Some(ActionId::Retry)),
            CatalogKind::DatabaseLocked => (tr(lang, "Data in use"), tr(lang, "Another Moth window may be open."), vec![tr(lang, "Close it, then retry.")], Some(ActionId::Retry)),
            CatalogKind::ClockOutOfStep => (
                tr(lang, "Clocks don't match"),
                tr(lang, "Another device's changes are dated ahead of this clock. Moth holds them until this clock catches up."),
                vec![tr(lang, "Set the correct date, time and time zone on both devices.")],
                None,
            ),
            CatalogKind::SyncFileUnreadable => (
                tr(lang, "Can't open a sync file"),
                tr(lang, "It may still be downloading, or Moth lacks permission."),
                vec![tr(lang, "Wait for the download, or allow Moth to read the folder.")],
                Some(ActionId::OpenSyncSettings),
            ),
            // The words of the store's Changed line (`connector_state`); the report tells us which store changed.
            CatalogKind::StoreAnswerChanged => (
                subject.map_or_else(|| tr(lang, "Can't read a store's game list"), |store| crate::connector_state::cant_read(lang, store)),
                crate::connector_state::needs_update(lang),
                vec![tr(lang, "Send a report.")],
                Some(ActionId::SendReport),
            ),
        };
        let banner = cause.clone();
        CatalogEntry { kind: self, title, cause, fixes, action, banner }
    }

    /// The store name a store problem (sign-in expired, answer changed) is about, read from the id at the
    /// start of its detail text.
    pub fn subject_from_detail(self, detail: &str) -> Option<String> {
        if self == CatalogKind::LanDeviceUnreachable {
            return Some(detail.trim().to_string()).filter(|d| !d.is_empty());
        }
        if !matches!(self, CatalogKind::StoreLoginExpired | CatalogKind::StoreAnswerChanged) {
            return None;
        }
        let id = detail.split_whitespace().next()?.to_lowercase();
        let name = match id.trim_end_matches(':') {
            "steam" => "Steam",
            "gog" => "GOG",
            "epic" => "Epic",
            "itch" => "itch.io",
            "xbox" => "Xbox",
            "playstation" => "PlayStation",
            "switch" => "Nintendo Switch",
            _ => return None,
        };
        Some(name.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Folder,
    Network,
    Store,
    Other,
}

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

pub fn classify(text: &str, source: Source) -> Option<CatalogKind> {
    let t = text.to_lowercase();
    if has_any(&t, &["no space left on device", "database or disk is full", "disk is full", "not enough space on the disk"]) {
        return Some(CatalogKind::DiskFull);
    }
    if has_any(&t, &["database is locked", "database table is locked"]) {
        return Some(CatalogKind::DatabaseLocked);
    }
    if t.contains("secret store is locked") {
        return Some(CatalogKind::SecretStoreLocked);
    }
    if t.contains("sync is paused") {
        return Some(CatalogKind::SyncPausedForRepair);
    }
    if has_any(&t, &["google sign-in was refused", "google refused the sign-in"]) {
        return Some(CatalogKind::DriveSignInExpired);
    }
    if has_any(&t, &["it may have expired", "sign-in expired", "sign in again"]) {
        return Some(CatalogKind::StoreLoginExpired);
    }
    match source {
        Source::Folder if has_any(&t, &["read-only file system", "permission denied", "access is denied"]) => Some(CatalogKind::SyncFolderReadOnly),
        Source::Folder if has_any(&t, &["no such file or directory", "cannot find the path", "cannot find the file", "not a directory"]) => Some(CatalogKind::SyncFolderMissing),
        Source::Network if has_any(&t, &["connection refused", "timed out", "failed to lookup address", "no route to host", "network is unreachable", "could not resolve"]) => {
            Some(CatalogKind::LanDeviceUnreachable)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SendResult {
    Sent,
    Offline,
    TooLarge,
    RateLimited,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ResultButton {
    Close,
    SaveToFile,
    TryAgain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ResultAction {
    pub button: ResultButton,
    pub label: String,
    pub lamp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SendOutcome {
    pub result: SendResult,
    pub message: String,
    pub report_id: Option<String>,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number | null"))]
    pub issue_number: Option<u64>,
    pub actions: Vec<ResultAction>,
}

fn action(lang: Lang, button: ResultButton, lamp: bool) -> ResultAction {
    let label = match button {
        ResultButton::Close => "Close",
        ResultButton::SaveToFile => "Save to file",
        ResultButton::TryAgain => "Try again",
    };
    ResultAction { button, label: tr(lang, label), lamp }
}

pub fn send_outcome(lang: Lang, status: Option<u16>, report_id: Option<String>, issue_number: Option<u64>) -> SendOutcome {
    use ResultButton::{Close, SaveToFile, TryAgain};
    let (result, message, actions) = match status {
        Some(201) => (SendResult::Sent, "Thanks. Report saved.", vec![action(lang, Close, true)]),
        Some(413) => (SendResult::TooLarge, "Report is too large. Save it to a file.", vec![action(lang, SaveToFile, true), action(lang, Close, false)]),
        Some(429) => (SendResult::RateLimited, "You've sent a lot of reports. Try again in an hour.", vec![action(lang, SaveToFile, false), action(lang, Close, false)]),
        None => (SendResult::Offline, "No connection. Save it to a file instead?", vec![action(lang, Close, false), action(lang, SaveToFile, true)]),
        Some(_) => (SendResult::Failed, "Couldn't send the report. Try again, or save it to a file.", vec![action(lang, SaveToFile, false), action(lang, TryAgain, true)]),
    };
    let sent = result == SendResult::Sent;
    SendOutcome { result, message: tr(lang, message), report_id: report_id.filter(|id| sent && !id.trim().is_empty()), issue_number: issue_number.filter(|_| sent), actions }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_device_notice_is_named_from_its_detail() {
        assert_eq!(CatalogKind::LanDeviceUnreachable.subject_from_detail("Mira's phone").as_deref(), Some("Mira's phone"));
        assert_eq!(CatalogKind::LanDeviceUnreachable.subject_from_detail(" ").as_deref(), None);
    }

    #[test]
    fn every_kind_has_a_token_a_title_a_cause_and_round_trips() {
        for kind in ALL {
            let e = kind.entry();
            assert_eq!(e.kind, kind);
            assert!(!e.title.is_empty() && !e.cause.is_empty(), "{kind:?}");
            assert_eq!(CatalogKind::from_token(kind.token()), Some(kind));
            assert!(kind.token().chars().all(|c| c.is_ascii_lowercase() || c == '_') && kind.token().len() <= 64);
        }
        let tokens: std::collections::BTreeSet<_> = ALL.iter().map(|k| k.token()).collect();
        assert_eq!(tokens.len(), ALL.len());
    }

    #[test]
    fn every_entry_has_one_fix() {
        for kind in ALL {
            assert_eq!(kind.entry().fixes.len(), 1, "{kind:?}");
        }
    }

    #[test]
    fn a_japanese_sentence_uses_japanese_full_stops() {
        for kind in [CatalogKind::SecretStoreLocked, CatalogKind::DatabaseLocked, CatalogKind::DiskFull] {
            let e = kind.entry_in(Lang::Japanese);
            let s = e.sentence_in(Lang::Japanese);
            assert!(s.contains(&e.title) && s.contains(&e.cause) && s.contains(&e.fixes[0]), "{s}");
            assert!(!s.contains(". ") && !s.contains("。 ") && s.contains(&format!("{}。", e.title)), "{s}");
        }
        let en = CatalogKind::DiskFull.entry();
        assert_eq!(en.sentence(), "Disk full. Moth can't save. Free some space, then retry.");
    }

    #[test]
    fn default_steps_are_report_tokens() {
        for kind in ALL {
            let step = kind.default_step();
            assert!(step.len() <= 64 && step.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && step.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "{kind:?}");
        }
    }

    #[test]
    fn a_kind_without_a_fix_has_something_to_press() {
        for kind in ALL {
            let e = kind.entry();
            assert!(!e.fixes.is_empty() || e.action.is_some(), "{kind:?}");
        }
    }

    #[test]
    fn the_ten_kinds_read_as_frame_1f() {
        let rows: [(CatalogKind, &str, &str, &[&str], ActionId); 10] = [
            (CatalogKind::UnreadableChunk, "Can't read a sync file from another device", "It may use a different sync code.", &["Use the same sync code on both."], ActionId::OpenSyncSettings),
            (CatalogKind::SyncPausedForRepair, "Sync paused", "Moth found conflicting data and paused sync.", &["Send a report."], ActionId::SendReport),
            (CatalogKind::SecretStoreLocked, "Keyring locked", "Moth can't read your saved sign-ins.", &["Unlock your keyring, then retry."], ActionId::Retry),
            (CatalogKind::SyncFolderMissing, "Sync folder not found", "It was moved or its drive is disconnected.", &["Reconnect the drive or choose the folder again."], ActionId::ChooseFolder),
            (CatalogKind::SyncFolderReadOnly, "Can't write to the sync folder", "It may be read-only.", &["Allow Moth to write there, or choose another folder."], ActionId::ChooseFolder),
            (CatalogKind::DriveSignInExpired, "Online storage sign-in expired", "Sync stops until you sign in.", &["Sign in again."], ActionId::Reconnect),
            (CatalogKind::LanDeviceUnreachable, "Can't reach another device", "It's off or on another network.", &["Turn it on or use the same Wi-Fi."], ActionId::OpenSyncSettings),
            (CatalogKind::StoreLoginExpired, "Store sign-in expired", "Moth can't refresh the store.", &["Reconnect the store."], ActionId::Reconnect),
            (CatalogKind::DiskFull, "Disk full", "Moth can't save.", &["Free some space, then retry."], ActionId::Retry),
            (CatalogKind::DatabaseLocked, "Data in use", "Another Moth window may be open.", &["Close it, then retry."], ActionId::Retry),
        ];
        for (kind, title, cause, fixes, action) in rows {
            let e = kind.entry();
            assert_eq!((e.title.as_str(), e.cause.as_str(), e.action), (title, cause, Some(action)), "{kind:?}");
            assert_eq!(e.fixes, fixes.iter().map(|f| f.to_string()).collect::<Vec<_>>(), "{kind:?}");
            assert!((1..=3).contains(&e.fixes.len()));
        }
    }

    #[test]
    fn an_unopenable_file_does_not_blame_the_sync_code() {
        let e = CatalogKind::SyncFileUnreadable.entry();
        assert_eq!(e.title, "Can't open a sync file");
        assert!(e.cause.contains("still be downloading") && !e.sentence().contains("sync code"), "{}", e.sentence());
        assert_eq!(CatalogKind::from_token("sync_file_unreadable"), Some(CatalogKind::SyncFileUnreadable));
    }

    #[test]
    fn a_changed_store_answer_reads_like_the_store_row_and_asks_for_a_report() {
        let kind = CatalogKind::StoreAnswerChanged;
        assert_eq!((kind.token(), kind.default_step()), ("store_answer_changed", "store_sync"));
        let subject = kind.subject_from_detail("gog sync failed: GOG sent a library page Moth could not read, so the reload was stopped.");
        assert_eq!(subject.as_deref(), Some("GOG"));
        let e = kind.entry_for_in(Lang::English, subject.as_deref());
        assert_eq!((e.title.as_str(), e.cause.as_str(), e.action), ("Can't read the game list from GOG", "Moth needs an update.", Some(ActionId::SendReport)));
        assert_eq!(e.title, crate::connector_state::cant_read(Lang::English, "GOG"), "the same words as the Settings row");
        assert_eq!(e.fixes, ["Send a report."]);
        assert_eq!(kind.subject_from_detail("itch sync failed: x").as_deref(), Some("itch.io"));
        assert_eq!(kind.entry().title, "Can't read a store's game list");
        assert_eq!(classify("Steam sent a library page Moth could not read, so the reload was stopped.", Source::Store), None, "only the typed error records this kind, never its words");
    }

    #[test]
    fn the_report_worker_opens_an_issue_for_every_catalog_kind() {
        let worker = include_str!("../../worker/src/validate.js");
        for kind in ALL {
            assert!(worker.contains(&format!("\"{}\"", kind.token())), "worker/src/validate.js ISSUE_KINDS lacks {}", kind.token());
        }
    }

    #[test]
    fn the_repair_banner_keeps_the_full_sentence_and_the_row_the_short_one() {
        let e = CatalogKind::SyncPausedForRepair.entry();
        assert_eq!(e.banner, "Moth found conflicting data and paused sync.");
        assert!(e.banner.starts_with(&e.cause));
        assert_eq!(CatalogKind::UnreadableChunk.entry().banner, CatalogKind::UnreadableChunk.entry().cause);
    }

    #[test]
    fn labels_say_send_a_report_everywhere() {
        assert_eq!(ActionId::SendReport.label(), "Send a report");
        assert_eq!((ActionId::Retry.label(), ActionId::ChooseFolder.label()), ("Retry", "Choose folder"));
    }

    #[test]
    fn a_store_login_names_the_real_store_and_a_device_its_name() {
        let epic = CatalogKind::StoreLoginExpired.entry_for_in(Lang::English, Some("Epic"));
        assert_eq!(epic.title, "Epic sign-in expired");
        assert_eq!(epic.cause, "Moth can't refresh Epic.");
        assert_eq!(epic.fixes, vec!["Reconnect Epic.".to_string()]);
        assert_eq!(CatalogKind::LanDeviceUnreachable.entry_for_in(Lang::English, Some("Mira's phone")).title, "Can't reach Mira's phone");
        assert_eq!(CatalogKind::StoreLoginExpired.subject_from_detail("epic sync failed: x").as_deref(), Some("Epic"));
        assert_eq!(CatalogKind::StoreLoginExpired.subject_from_detail("gog sync failed").as_deref(), Some("GOG"));
        assert_eq!(CatalogKind::StoreLoginExpired.subject_from_detail("mystery sync failed"), None);
        assert_eq!(CatalogKind::DiskFull.subject_from_detail("epic"), None);
    }

    #[test]
    fn secret_store_locked_is_found_in_the_secret_store_error() {
        assert_eq!(classify("the secret store is locked: locked", Source::Other), Some(CatalogKind::SecretStoreLocked));
        assert_eq!(CatalogKind::SecretStoreLocked.entry().action, Some(ActionId::Retry));
    }

    #[test]
    fn a_missing_folder_and_a_read_only_one_are_told_apart() {
        assert_eq!(classify("No such file or directory (os error 2)", Source::Folder), Some(CatalogKind::SyncFolderMissing));
        assert_eq!(classify("Read-only file system (os error 30)", Source::Folder), Some(CatalogKind::SyncFolderReadOnly));
        assert_eq!(classify("Permission denied (os error 13)", Source::Folder), Some(CatalogKind::SyncFolderReadOnly));
        assert_eq!(classify("No such file or directory (os error 2)", Source::Other), None);
        assert_eq!(CatalogKind::SyncFolderMissing.entry().action, Some(ActionId::ChooseFolder));
        assert_eq!(CatalogKind::SyncFolderReadOnly.entry().action, Some(ActionId::ChooseFolder));
    }

    #[test]
    fn drive_and_store_sign_ins_are_told_apart() {
        assert_eq!(classify("Google sign-in was refused (400)", Source::Other), Some(CatalogKind::DriveSignInExpired));
        assert_eq!(classify("couldn't refresh the GOG sign-in (it may have expired)", Source::Store), Some(CatalogKind::StoreLoginExpired));
        assert_eq!(classify("Sign in again to keep refreshing.", Source::Store), Some(CatalogKind::StoreLoginExpired));
        assert_eq!(CatalogKind::DriveSignInExpired.entry().action, Some(ActionId::Reconnect));
        assert_eq!(CatalogKind::StoreLoginExpired.entry().action, Some(ActionId::Reconnect));
    }

    #[test]
    fn an_unreachable_device_is_found_only_for_network_errors() {
        assert_eq!(classify("Connection refused (os error 111)", Source::Network), Some(CatalogKind::LanDeviceUnreachable));
        assert_eq!(classify("Connection refused (os error 111)", Source::Store), None);
        assert_eq!(CatalogKind::LanDeviceUnreachable.entry().fixes.len(), 1);
    }

    #[test]
    fn a_full_disk_and_a_busy_database_are_found() {
        assert_eq!(classify("No space left on device (os error 28)", Source::Other), Some(CatalogKind::DiskFull));
        assert_eq!(classify("database or disk is full", Source::Other), Some(CatalogKind::DiskFull));
        assert_eq!(classify("database is locked", Source::Other), Some(CatalogKind::DatabaseLocked));
        assert_eq!(CatalogKind::DiskFull.entry().action, Some(ActionId::Retry));
        assert_eq!(CatalogKind::DatabaseLocked.entry().action, Some(ActionId::Retry));
    }

    #[test]
    fn the_clock_notice_says_whose_fix_it_is() {
        let e = CatalogKind::ClockOutOfStep.entry();
        assert_eq!(e.title, "Clocks don't match");
        assert!(e.cause.contains("holds them"));
        assert_eq!(e.fixes, vec!["Set the correct date, time and time zone on both devices.".to_string()]);
        assert_eq!(e.action, None);
        assert_eq!(CatalogKind::ClockOutOfStep.token(), "clock_out_of_step");
        assert_eq!(classify("another device's clock is ahead", Source::Other), None);
    }

    #[test]
    fn a_pause_for_repair_is_found_in_the_refusal() {
        assert_eq!(classify("sync is paused: the data needs repair", Source::Other), Some(CatalogKind::SyncPausedForRepair));
    }

    #[test]
    fn text_with_no_known_cause_has_no_kind() {
        assert_eq!(classify("something odd happened", Source::Folder), None);
        assert_eq!(classify("", Source::Network), None);
    }

    #[test]
    fn delivery_outcomes_have_plain_wording() {
        let sent = send_outcome(Lang::English, Some(201), Some("r1".into()), Some(12));
        assert_eq!((sent.result, sent.message.as_str(), sent.report_id.as_deref(), sent.issue_number), (SendResult::Sent, "Thanks. Report saved.", Some("r1"), Some(12)));
        let no_id = send_outcome(Lang::English, Some(201), None, None);
        assert_eq!((no_id.result, no_id.report_id), (SendResult::Sent, None));
        assert_eq!(send_outcome(Lang::English, Some(201), Some(" ".into()), None).report_id, None);
        let cases = [
            (Some(413), SendResult::TooLarge, "Report is too large. Save it to a file."),
            (Some(429), SendResult::RateLimited, "You've sent a lot of reports. Try again in an hour."),
            (None, SendResult::Offline, "No connection. Save it to a file instead?"),
            (Some(500), SendResult::Failed, "Couldn't send the report. Try again, or save it to a file."),
            (Some(415), SendResult::Failed, "Couldn't send the report. Try again, or save it to a file."),
            (Some(422), SendResult::Failed, "Couldn't send the report. Try again, or save it to a file."),
        ];
        for (status, result, message) in cases {
            let o = send_outcome(Lang::English, status, Some("x".into()), Some(1));
            assert_eq!((o.result, o.message.as_str()), (result, message), "{status:?}");
            assert!(o.report_id.is_none() && o.issue_number.is_none());
        }
    }

    #[test]
    fn each_result_offers_the_buttons_of_frame_07() {
        let labels = |status| send_outcome(Lang::English, status, None, None).actions.iter().map(|a| (a.label.clone(), a.lamp)).collect::<Vec<_>>();
        assert_eq!(labels(Some(201)), vec![("Close".to_string(), true)]);
        assert_eq!(labels(None), vec![("Close".to_string(), false), ("Save to file".to_string(), true)]);
        assert_eq!(labels(Some(413)), vec![("Save to file".to_string(), true), ("Close".to_string(), false)]);
        assert_eq!(labels(Some(429)), vec![("Save to file".to_string(), false), ("Close".to_string(), false)]);
        assert_eq!(labels(Some(502)), vec![("Save to file".to_string(), false), ("Try again".to_string(), true)]);
    }

    #[test]
    fn the_locked_advice_names_the_phone_on_android_and_the_keyring_elsewhere() {
        assert_eq!(locked_wording(Lang::English, false), ("Keyring locked".to_string(), "Unlock your keyring, then retry.".to_string()));
        assert_eq!(locked_wording(Lang::English, true), ("Secure storage locked".to_string(), "Unlock your phone, then retry.".to_string()));
    }
}
