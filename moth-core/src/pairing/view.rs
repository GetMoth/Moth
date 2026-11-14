use serde::Serialize;

use super::code::display;
use super::offer::countdown;
use super::preview::{Counts, DeviceKind};
use crate::i18n::{helpers::thousands, tr, tr_with, Lang};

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
}

pub fn pairing_copy(lang: Lang) -> PairingCopy {
    PairingCopy {
        choose_title: tr(lang, "Pair another device"),
        choose_body: tr(lang, "One device shows a code, the other scans or types it. Your library, play and lists then stay the same on both. Nothing goes through a server."),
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
        denied_title: tr(lang, "The camera did not start"),
        denied_body: tr(lang, "The camera could not be used. Try again, or type the code from your other device."),
        scan_again: tr(lang, "Try again"),
        no_wifi_title: tr(lang, "Not on Wi-Fi"),
        no_wifi_body: tr(lang, "Pairing finds your other device over the Wi-Fi at home, and this phone is not connected to it. Join the same Wi-Fi as the other device, then pair again."),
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
        tv_body: tr(lang, "On your other device, open Moth > Pair and scan this."),
        or_type: tr(lang, "Or type"),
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
    pub merge: Option<MergeView>,
    pub primary: Option<String>,
    pub secondary: Option<String>,
    pub copy: PairingCopy,
}

fn merge_view(lang: Lang, input: &ViewInput, other: &str) -> Option<MergeView> {
    let (mine, theirs) = (input.mine?, input.theirs?);
    let (mine_n, theirs_n) = (thousands(lang, i64::from(mine.games)), thousands(lang, i64::from(theirs.games)));
    Some(MergeView {
        sentence: tr_with(lang, "This device has {} games and the other has {}. They will be combined.", &[&mine_n, &theirs_n]),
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
        PairingStep::Showing => (tr(lang, "Pair another device"), tr(lang, "On your other device, open Moth > Pair and scan this."), None, Some("Cancel")),
        PairingStep::Expired => (tr(lang, "This code has expired"), String::new(), Some("Show a new code"), Some("Cancel")),
        PairingStep::Connecting => {
            let line = match &input.folder {
                Some(f) => tr_with(lang, "Finding {} through {}", &[&other_name, f]),
                None => tr_with(lang, "Finding {} on this network", &[&other_name]),
            };
            (tr(lang, "Pairing"), line, None, Some("Cancel"))
        }
        PairingStep::Merge => (tr(lang, "Combine your libraries"), String::new(), Some("Combine"), Some("Cancel")),
        PairingStep::Paired => (tr_with(lang, "Paired with {}", &[&other_name]), tr(lang, "Your library is being matched. This can take a few minutes the first time."), Some("Done"), None),
        PairingStep::Wrong => (tr(lang, "Enter the code"), tr(lang, "That code didn't work. It may have expired. Ask the other device for a new one."), Some("Type it again"), Some("Back")),
        PairingStep::Unreachable => (tr(lang, "Pairing"), tr_with(lang, "We can't reach {} yet. Put both devices on the same Wi-Fi, or pick a shared folder.", &[&other_name]), Some("Try again"), Some("Pick a folder")),
        PairingStep::AlreadyPaired => (tr(lang, "Already paired"), tr_with(lang, "You're already paired with {}. Nothing to do.", &[&other_name]), Some("Done"), None),
        PairingStep::SelfScan => (tr(lang, "Enter the code"), tr(lang, "That's this device's own code. Enter it on your other device instead."), None, Some("Back to my code")),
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
        merge: if input.step == PairingStep::Merge { merge_view(lang, input, &other_name) } else { None },
        primary: primary.map(|p| tr(lang, p)),
        secondary: secondary.map(|p| tr(lang, p)),
        copy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    fn input(step: PairingStep) -> ViewInput {
        ViewInput { step, this_name: "Mira's PC".into(), this_kind: DeviceKind::Pc, this_os: "Linux".into(), other_name: Some("Mira's phone".into()), other_kind: Some(DeviceKind::Phone), code: Some("K7QM2XDF".into()), qr: Some("moth-pair:1?c=K7QM2XDF&a=".into()), seconds_left: Some(581), mine: Some(Counts { games: 1250, sessions: 9000, devices: 1 }), theirs: Some(Counts { games: 311, sessions: 800, devices: 1 }), folder: None, waiting_on_other: false }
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
        assert_eq!(view(Lang::English, &input(PairingStep::Wrong)).body, "That code didn't work. It may have expired. Ask the other device for a new one.");
        assert_eq!(view(Lang::English, &input(PairingStep::SelfScan)).secondary.as_deref(), Some("Back to my code"));
        let u = view(Lang::English, &input(PairingStep::Unreachable));
        assert_eq!((u.primary.as_deref(), u.secondary.as_deref()), (Some("Try again"), Some("Pick a folder")));
        assert_eq!(view(Lang::English, &input(PairingStep::AlreadyPaired)).body, "You're already paired with Mira's phone. Nothing to do.");
        assert_eq!(view(Lang::English, &input(PairingStep::Expired)).title, "This code has expired");
    }

    #[test]
    fn connecting_names_the_folder_when_one_is_set() {
        let mut i = input(PairingStep::Connecting);
        assert_eq!(view(Lang::English, &i).body, "Finding Mira's phone on this network");
        i.folder = Some("~/Dropbox/Moth".into());
        assert_eq!(view(Lang::English, &i).body, "Finding Mira's phone through ~/Dropbox/Moth");
        i.other_name = None;
        assert_eq!(view(Lang::English, &i).body, "Finding the other device through ~/Dropbox/Moth");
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
