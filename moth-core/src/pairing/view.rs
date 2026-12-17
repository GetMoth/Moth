use serde::Serialize;

use super::code::display;
use super::exchange::Role;
use super::offer::countdown;
use super::preview::{Counts, DeviceKind};
use crate::i18n::{helpers::thousands, tr, tr_plural_grouped_with, tr_with, Lang};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingStep"))]
#[serde(rename_all = "snake_case")]
pub enum PairingStep {
    Choose,
    Showing,
    Expired,
    Connecting,
    Merge,
    Paired,
    Wrong,
    Unreachable,
    AlreadyPaired,
    SelfScan,
    /// The other device cancelled while the two were connected.
    Cancelled,
    /// The showing device lost the connection after the code was accepted.
    Dropped,
}

/// Everything the view is built from. Nothing here is a key; the code is the one secret the screen shows.
#[derive(Debug, Clone)]
pub struct ViewInput {
    pub step: PairingStep,
    pub this_name: String,
    pub this_kind: DeviceKind,
    pub this_os: String,
    pub other_name: Option<String>,
    pub other_kind: Option<DeviceKind>,
    pub code: Option<String>,
    pub qr: Option<String>,
    pub seconds_left: Option<i64>,
    pub mine: Option<Counts>,
    pub theirs: Option<Counts>,
    pub folder: Option<String>,
    pub waiting_on_other: bool,
    /// This device's local address, shown under the code so a device that can't find it can type it.
    pub address: Option<String>,
    /// The code was closed after too many wrong tries, not by time.
    pub too_many_tries: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingDeviceCard"))]
pub struct DeviceCard {
    pub name: String,
    pub platform: String,
    pub icon: String,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingMergeView"))]
pub struct MergeView {
    pub mine_count: String,
    pub mine_label: String,
    pub theirs_count: String,
    pub theirs_label: String,
    pub sentence: String,
    pub what_it_means: String,
    pub cancel: String,
    pub combine: String,
    pub waiting: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingChoice"))]
pub struct Choice {
    pub title: String,
    pub sub: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingCopy"))]
pub struct PairingCopy {
    pub choose_title: String,
    pub choose_body: String,
    pub show: Choice,
    pub enter: Choice,
    pub joining_title: String,
    pub joining_body: String,
    pub join: String,
    pub back: String,
    pub cancel: String,
    pub scan_title: String,
    pub scan_body: String,
    pub scan_to_typed: String,
    pub denied_title: String,
    pub denied_body: String,
    pub scan_again: String,
    pub no_wifi_title: String,
    pub no_wifi_body: String,
    pub open_wifi: String,
    pub try_anyway: String,
    pub typed_title: String,
    pub keypad_alphabet: String,
    pub hint_type: String,
    pub hint_delete: String,
    pub hint_join: String,
    pub hint_new_code: String,
    pub hint_cancel: String,
    pub tv_title: String,
    pub tv_body: String,
    pub or_type: String,
    pub address_open: String,
    pub address_show: String,
    pub address_title: String,
    pub address_body: String,
    pub address_label: String,
    pub address_try: String,
}

pub fn pairing_copy(lang: Lang) -> PairingCopy {
    PairingCopy {
        choose_title: tr(lang, "Pair another device"),
        choose_body: tr(lang, "One device shows a code, the other scans or types it. Library, play and lists then match on both. No server."),
        show: Choice { title: tr(lang, "Show a code on this device"), sub: tr(lang, "Then scan or type it on the other one") },
        enter: Choice { title: tr(lang, "Enter a code from another device"), sub: tr(lang, "The other device is already showing one") },
        joining_title: tr(lang, "Enter the code"),
        joining_body: tr(lang, "Type the 8 characters shown on your other device."),
        join: tr(lang, "Join"),
        back: tr(lang, "Back"),
        cancel: tr(lang, "Cancel"),
        scan_title: tr(lang, "Scan the code"),
        scan_body: tr(lang, "Point the camera at the code on your other device."),
        scan_to_typed: tr(lang, "Enter the code instead"),
        denied_title: tr(lang, "The camera didn't start"),
        denied_body: tr(lang, "The camera couldn't be used. Try again, or type the code from your other device."),
        scan_again: tr(lang, "Try again"),
        no_wifi_title: tr(lang, "Not on Wi-Fi"),
        no_wifi_body: tr(lang, "Pairing needs the same Wi-Fi as the other device. Join it, then pair again."),
        open_wifi: tr(lang, "Open Wi-Fi settings"),
        try_anyway: tr(lang, "Try anyway"),
        typed_title: tr(lang, "Enter the code"),
        keypad_alphabet: "0123456789ABCDEFGHJKMNPQRSTVWXYZ".into(),
        hint_type: tr(lang, "Type"),
        hint_delete: tr(lang, "Delete"),
        hint_join: tr(lang, "Join"),
        hint_new_code: tr(lang, "New code"),
        hint_cancel: tr(lang, "Cancel"),
        tv_title: tr(lang, "Pair another device"),
        tv_body: tr(lang, "On your other device, choose Pair a device and scan this."),
        or_type: tr(lang, "Or type"),
        address_open: tr(lang, "Type its address"),
        address_show: tr(lang, "Show this device's address"),
        address_title: tr(lang, "Type the other device's address"),
        address_body: tr(lang, "It's shown under the code on the other device."),
        address_label: tr(lang, "Address"),
        address_try: tr(lang, "Try this address"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingView"))]
pub struct PairingView {
    pub step: PairingStep,
    pub title: String,
    pub body: String,
    pub this_device: DeviceCard,
    pub other_device: Option<DeviceCard>,
    pub code: Option<String>,
    pub qr: Option<String>,
    pub seconds_left: Option<i64>,
    pub countdown: Option<String>,
    pub expires_line: Option<String>,
    /// "This device's address: 192.168.1.20", while a code is shown; the page shows it only when asked, so a
    /// shared picture of the code does not carry it.
    pub address_line: Option<String>,
    pub merge: Option<MergeView>,
    pub primary: Option<String>,
    pub secondary: Option<String>,
    pub copy: PairingCopy,
}

fn merge_view(lang: Lang, input: &ViewInput, other: &str) -> Option<MergeView> {
    let (mine, theirs) = (input.mine?, input.theirs?);
    let (mine_n, theirs_n) = (thousands(lang, i64::from(mine.games)), thousands(lang, i64::from(theirs.games)));
    Some(MergeView {
        sentence: tr_plural_grouped_with(lang, i64::from(mine.games), "This device has {} game and the other has {}. They will be combined.", "This device has {} games and the other has {}. They will be combined.", &[&theirs_n]),
        mine_count: mine_n,
        mine_label: tr_with(lang, "games on {}", &[&input.this_name]),
        theirs_count: theirs_n,
        theirs_label: tr_with(lang, "games on {}", &[other]),
        what_it_means: tr(lang, "A game on both becomes one entry, with its hours added up."),
        cancel: tr(lang, "Cancel"),
        combine: tr(lang, "Combine"),
        waiting: input.waiting_on_other.then(|| tr_with(lang, "Waiting for {}", &[other])),
    })
}

pub fn view(lang: Lang, input: &ViewInput) -> PairingView {
    let copy = pairing_copy(lang);
    let other_name = input.other_name.clone().unwrap_or_else(|| tr(lang, "the other device"));
    let other_kind = input.other_kind.unwrap_or(DeviceKind::Phone);
    let this_device = DeviceCard { name: input.this_name.clone(), platform: input.this_kind.platform(&input.this_os), icon: input.this_kind.icon().into(), tag: Some(tr(lang, "this device")) };
    let other_device = input.other_name.as_ref().map(|n| DeviceCard { name: n.clone(), platform: other_kind.platform(""), icon: other_kind.icon().into(), tag: None });
    let (title, body, primary, secondary): (String, String, Option<&str>, Option<&str>) = match input.step {
        PairingStep::Choose => (copy.choose_title.clone(), copy.choose_body.clone(), None, None),
        PairingStep::Showing => (tr(lang, "Pair another device"), tr(lang, "On your other device, choose Pair a device and scan this."), None, Some("Cancel")),
        PairingStep::Expired if input.too_many_tries => (tr(lang, "This code has expired"), tr(lang, "It was typed wrong too many times. Show a new code to try again."), Some("Show a new code"), Some("Cancel")),
        PairingStep::Expired => (tr(lang, "This code has expired"), String::new(), Some("Show a new code"), Some("Cancel")),
        PairingStep::Connecting => {
            let line = match &input.folder {
                Some(f) => tr_with(lang, "Finding {} through {}", &[&other_name, &folder_name(f)]),
                None => tr_with(lang, "Finding {} on this network", &[&other_name]),
            };
            (tr(lang, "Pairing"), line, None, Some("Cancel"))
        }
        PairingStep::Merge => (tr(lang, "Combine your libraries"), String::new(), Some("Combine"), Some("Cancel")),
        PairingStep::Paired => (tr_with(lang, "Paired with {}", &[&other_name]), tr(lang, "Matching your library. This can take a few minutes."), Some("Done"), None),
        PairingStep::Wrong => (tr(lang, "Enter the code"), tr(lang, "The code didn't work or has expired. Ask the other device for a new one."), Some("Type it again"), Some("Back")),
        PairingStep::Unreachable => (tr(lang, "Pairing"), tr_with(lang, "Can't reach {}. Use the same Wi-Fi, or pick a shared folder.", &[&other_name]), Some("Try again"), Some("Pick a folder")),
        PairingStep::AlreadyPaired => (tr(lang, "Already paired"), tr_with(lang, "You're already paired with {}. Nothing to do.", &[&other_name]), Some("Done"), None),
        PairingStep::SelfScan => (tr(lang, "Enter the code"), tr(lang, "That's this device's own code. Enter it on your other device instead."), None, Some("Back to my code")),
        PairingStep::Cancelled => (tr(lang, "Pairing stopped"), tr_with(lang, "{} cancelled pairing.", &[&other_name]), Some("Done"), None),
        PairingStep::Dropped => (tr(lang, "The connection dropped"), tr_with(lang, "Lost the connection to {}. Show a new code to try again.", &[&other_name]), Some("Show a new code"), Some("Cancel")),
    };
    PairingView {
        step: input.step,
        title,
        body,
        this_device,
        other_device,
        code: input.code.as_deref().map(display),
        qr: input.qr.clone(),
        seconds_left: input.seconds_left,
        countdown: input.seconds_left.map(countdown),
        expires_line: input.seconds_left.map(|s| tr_with(lang, "Expires in {}", &[&countdown(s)])),
        address_line: input.address.as_ref().filter(|_| input.step == PairingStep::Showing).map(|a| tr_with(lang, "This device's address: {}", &[a])),
        merge: if input.step == PairingStep::Merge { merge_view(lang, input, &other_name) } else { None },
        primary: primary.map(|p| tr(lang, p)),
        secondary: secondary.map(|p| tr(lang, p)),
        copy,
    }
}

/// What went wrong reaching the code through a shared folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderTrouble {
    FolderMissing,
    NoCode,
}

/// "Dropbox › Moth" for `~/Dropbox/Moth`: the last two parts of the folder's path, as the dialog's folder row shows it.
pub fn folder_name(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "~").collect();
    match parts.len() {
        0 => path.to_string(),
        1 => parts[0].to_string(),
        n => format!("{} › {}", parts[n - 2], parts[n - 1]),
    }
}

/// The pairing view for two devices pairing through a shared folder (`input.folder` names it): the same steps as
/// network pairing, with the folder's words where they differ.
pub fn folder_view(lang: Lang, input: &ViewInput, role: Role, trouble: Option<FolderTrouble>) -> PairingView {
    let mut v = view(lang, input);
    let folder = folder_name(input.folder.as_deref().unwrap_or_default());
    let other = input.other_name.clone().unwrap_or_else(|| tr(lang, "the other device"));
    let words = match (input.step, trouble) {
        (PairingStep::Choose, _) => Some((tr(lang, "Sync through a folder"), tr_with(lang, "Both devices use {}. One shows a code, the other types it.", &[&folder]))),
        (PairingStep::Showing, _) => Some((tr(lang, "Sync through a folder"), tr(lang, "Waiting for your other device…"))),
        (PairingStep::Connecting, _) => Some((tr(lang, "Sync through a folder"), tr_with(lang, "Looking for the code in {}", &[&folder]))),
        (PairingStep::Paired, _) if role == Role::Offerer => Some((tr(lang, "Syncing through a folder"), tr_with(lang, "{} now uses this folder too. Your libraries will match in a few minutes.", &[&other]))),
        (PairingStep::Paired, _) => Some((tr(lang, "Syncing through a folder"), tr_with(lang, "This device now uses the same folder as {}. Your libraries will match in a few minutes.", &[&other]))),
        (PairingStep::Cancelled, _) => Some((v.title.clone(), tr(lang, "Your other device stopped showing the code."))),
        (PairingStep::Wrong, _) => Some((tr(lang, "Sync through a folder"), v.body.clone())),
        (PairingStep::Unreachable, Some(FolderTrouble::NoCode)) => Some((tr(lang, "Sync through a folder"), tr_with(lang, "No code from your other device in {} yet. Wait for the folder to finish syncing, then try again.", &[&folder]))),
        (PairingStep::Unreachable, _) => Some((tr(lang, "Sync through a folder"), tr_with(lang, "Can't reach {}. Make sure the folder is there, then try again.", &[&folder]))),
        _ => None,
    };
    if let Some((title, body)) = words {
        v.title = title;
        v.body = body;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    fn input(step: PairingStep) -> ViewInput {
        ViewInput { step, this_name: "Mira's PC".into(), this_kind: DeviceKind::Pc, this_os: "Linux".into(), other_name: Some("Mira's phone".into()), other_kind: Some(DeviceKind::Phone), code: Some("K7QM2XDF".into()), qr: Some("moth-pair:1?c=K7QM2XDF&a=".into()), seconds_left: Some(581), mine: Some(Counts { games: 1250, sessions: 9000, devices: 1 }), theirs: Some(Counts { games: 311, sessions: 800, devices: 1 }), folder: None, waiting_on_other: false, address: None, too_many_tries: false }
    }

    #[test]
    fn showing_reads_like_the_frame() {
        let v = view(Lang::English, &input(PairingStep::Showing));
        assert_eq!(v.code.as_deref(), Some("K7QM-2XDF"));
        assert_eq!(v.expires_line.as_deref(), Some("Expires in 9:41"));
        assert_eq!(v.secondary.as_deref(), Some("Cancel"));
    }

    #[test]
    fn the_merge_preview_leads_with_numbers() {
        let v = view(Lang::English, &input(PairingStep::Merge));
        let m = v.merge.unwrap();
        assert_eq!((m.mine_count.as_str(), m.theirs_count.as_str()), ("1,250", "311"));
        assert_eq!(m.mine_label, "games on Mira's PC");
        assert_eq!(m.theirs_label, "games on Mira's phone");
        assert_eq!(m.sentence, "This device has 1,250 games and the other has 311. They will be combined.");
        assert_eq!(v.primary.as_deref(), Some("Combine"));
    }

    #[test]
    fn errors_use_the_frame_copy_and_never_blame() {
        assert_eq!(view(Lang::English, &input(PairingStep::Wrong)).body, "The code didn't work or has expired. Ask the other device for a new one.");
        assert_eq!(view(Lang::English, &input(PairingStep::SelfScan)).secondary.as_deref(), Some("Back to my code"));
        let u = view(Lang::English, &input(PairingStep::Unreachable));
        assert_eq!((u.primary.as_deref(), u.secondary.as_deref()), (Some("Try again"), Some("Pick a folder")));
        assert_eq!(view(Lang::English, &input(PairingStep::AlreadyPaired)).body, "You're already paired with Mira's phone. Nothing to do.");
        assert_eq!(view(Lang::English, &input(PairingStep::Expired)).title, "This code has expired");
    }

    #[test]
    fn every_ending_says_what_happened_and_offers_a_way_on() {
        let cancelled = view(Lang::English, &input(PairingStep::Cancelled));
        assert_eq!((cancelled.title.as_str(), cancelled.body.as_str()), ("Pairing stopped", "Mira's phone cancelled pairing."));
        assert_eq!(cancelled.primary.as_deref(), Some("Done"));
        let dropped = view(Lang::English, &input(PairingStep::Dropped));
        assert_eq!(dropped.body, "Lost the connection to Mira's phone. Show a new code to try again.");
        assert_eq!((dropped.primary.as_deref(), dropped.secondary.as_deref()), (Some("Show a new code"), Some("Cancel")));
        let mut tries = input(PairingStep::Expired);
        assert_eq!(view(Lang::English, &tries).body, "", "plain expiry keeps the frame's empty body");
        tries.too_many_tries = true;
        assert_eq!(view(Lang::English, &tries).body, "It was typed wrong too many times. Show a new code to try again.");
    }

    #[test]
    fn the_address_shows_only_beside_a_live_code() {
        let mut i = input(PairingStep::Showing);
        assert_eq!(view(Lang::English, &i).address_line, None);
        i.address = Some("192.168.1.20".into());
        assert_eq!(view(Lang::English, &i).address_line.as_deref(), Some("This device's address: 192.168.1.20"));
        i.step = PairingStep::Expired;
        assert_eq!(view(Lang::English, &i).address_line, None);
    }

    #[test]
    fn connecting_names_the_folder_when_one_is_set() {
        let mut i = input(PairingStep::Connecting);
        assert_eq!(view(Lang::English, &i).body, "Finding Mira's phone on this network");
        i.folder = Some("~/Dropbox/Moth".into());
        assert_eq!(view(Lang::English, &i).body, "Finding Mira's phone through Dropbox › Moth");
        i.other_name = None;
        assert_eq!(view(Lang::English, &i).body, "Finding the other device through Dropbox › Moth");
    }

    #[test]
    fn folder_pairing_names_the_folder_as_the_dialog_does_and_keeps_its_title() {
        assert_eq!(folder_name("~/Dropbox/Moth"), "Dropbox › Moth");
        assert_eq!(folder_name("C:\\Users\\Mira\\OneDrive\\Moth\\"), "OneDrive › Moth");
        assert_eq!(folder_name("/Moth"), "Moth");
        let mut i = input(PairingStep::Unreachable);
        i.folder = Some("~/Dropbox/Moth".into());
        let none = folder_view(Lang::English, &i, Role::Joiner, Some(FolderTrouble::NoCode));
        assert_eq!(none.title, "Sync through a folder");
        assert_eq!(none.body, "No code from your other device in Dropbox › Moth yet. Wait for the folder to finish syncing, then try again.");
        i.step = PairingStep::Wrong;
        assert_eq!(folder_view(Lang::English, &i, Role::Joiner, None).title, "Sync through a folder");
    }

    #[test]
    fn thousands_separators() {
        assert_eq!(thousands(Lang::English, 0), "0");
        assert_eq!(thousands(Lang::English, 999), "999");
        assert_eq!(thousands(Lang::English, 1000), "1,000");
        assert_eq!(thousands(Lang::English, 1234567), "1,234,567");
    }

    #[test]
    fn the_keypad_holds_exactly_the_code_alphabet() {
        assert_eq!(pairing_copy(Lang::English).keypad_alphabet.len(), 32);
    }
}
