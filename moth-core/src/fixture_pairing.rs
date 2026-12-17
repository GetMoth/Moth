//! Writes the pairing scenes the dev fixture serves (app/src/api/fixtures/pairing), one per step of request 03.
//! Every name and number is synthetic.

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;

use serde_json::Value;

use crate::i18n::Lang;

use crate::pairing::{folder_view, qr_payload, view, Counts, DeviceKind, FolderTrouble, PairingStep, Role, ViewInput};

const CODE: &str = "K7QM2XDF";

fn base(step: PairingStep) -> ViewInput {
    let addr: SocketAddr = "192.168.1.20:51734".parse().unwrap();
    ViewInput {
        step,
        this_name: "Mira's PC".into(),
        this_kind: DeviceKind::Pc,
        this_os: "Linux".into(),
        other_name: Some("Mira's phone".into()),
        other_kind: Some(DeviceKind::Phone),
        code: Some(CODE.into()),
        qr: Some(qr_payload(CODE, &[addr])),
        seconds_left: Some(581),
        mine: Some(Counts { games: 1250, sessions: 9120, devices: 1 }),
        theirs: Some(Counts { games: 311, sessions: 840, devices: 1 }),
        folder: None,
        waiting_on_other: false,
        address: Some("192.168.1.20".into()),
        too_many_tries: false,
    }
}

fn bare(step: PairingStep) -> ViewInput {
    ViewInput { code: None, qr: None, seconds_left: None, mine: None, theirs: None, ..base(step) }
}

fn scenes() -> Vec<(&'static str, ViewInput)> {
    vec![
        ("choose", ViewInput { other_name: None, other_kind: None, ..bare(PairingStep::Choose) }),
        ("showing", ViewInput { other_name: None, other_kind: None, ..ViewInput { mine: None, theirs: None, ..base(PairingStep::Showing) } }),
        ("expired", ViewInput { seconds_left: Some(0), other_name: None, other_kind: None, ..bare(PairingStep::Expired) }),
        ("connecting", bare(PairingStep::Connecting)),
        ("merge", ViewInput { code: None, qr: None, seconds_left: None, ..base(PairingStep::Merge) }),
        ("merge_waiting", ViewInput { code: None, qr: None, seconds_left: None, waiting_on_other: true, ..base(PairingStep::Merge) }),
        ("paired", bare(PairingStep::Paired)),
        ("wrong", ViewInput { other_name: None, other_kind: None, ..bare(PairingStep::Wrong) }),
        ("unreachable", bare(PairingStep::Unreachable)),
        ("already_paired", bare(PairingStep::AlreadyPaired)),
        ("self_scan", ViewInput { other_name: None, other_kind: None, ..bare(PairingStep::SelfScan) }),
        ("too_many_tries", ViewInput { seconds_left: Some(312), too_many_tries: true, other_name: None, other_kind: None, ..bare(PairingStep::Expired) }),
        ("cancelled", bare(PairingStep::Cancelled)),
        ("dropped", bare(PairingStep::Dropped)),
    ]
}

fn folder(step: PairingStep) -> ViewInput {
    ViewInput { folder: Some("~/Dropbox/Moth".into()), address: None, other_name: Some("Mira's Steam Deck".into()), other_kind: Some(DeviceKind::Deck), ..bare(step) }
}

fn folder_scenes() -> Vec<(&'static str, ViewInput, Role, Option<FolderTrouble>)> {
    vec![
        ("folder_choose", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Choose) }, Role::Offerer, None),
        ("folder_showing", ViewInput { code: Some(CODE.into()), seconds_left: Some(581), other_name: None, other_kind: None, ..folder(PairingStep::Showing) }, Role::Offerer, None),
        ("folder_connecting", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Connecting) }, Role::Joiner, None),
        ("folder_paired", folder(PairingStep::Paired), Role::Offerer, None),
        ("folder_joined", ViewInput { other_name: Some("Mira's PC".into()), other_kind: Some(DeviceKind::Pc), ..folder(PairingStep::Paired) }, Role::Joiner, None),
        ("folder_no_code", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Unreachable) }, Role::Joiner, Some(FolderTrouble::NoCode)),
        ("folder_missing", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Unreachable) }, Role::Joiner, Some(FolderTrouble::FolderMissing)),
        ("folder_wrong", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Wrong) }, Role::Joiner, None),
        ("folder_cancelled", ViewInput { other_name: None, other_kind: None, ..folder(PairingStep::Cancelled) }, Role::Joiner, None),
    ]
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/pairing")
}

fn rendered() -> Vec<(&'static str, String)> {
    let json = |v| serde_json::to_string_pretty(&v).unwrap() + "\n";
    let network = scenes().into_iter().map(|(name, input)| (name, json(view(Lang::English, &input))));
    let folder = folder_scenes().into_iter().map(|(name, input, role, trouble)| (name, json(folder_view(Lang::English, &input, role, trouble))));
    network.chain(folder).collect()
}

#[test]
fn write_pairing_scenes() {
    fs::create_dir_all(dir()).unwrap();
    for (name, text) in rendered() {
        fs::write(dir().join(format!("{name}.json")), text).unwrap();
    }
}

#[test]
fn the_scenes_are_byte_stable_and_the_frames_read_as_designed() {
    assert_eq!(rendered(), rendered());
    let get = |n: &str| serde_json::from_str::<Value>(&rendered().into_iter().find(|(name, _)| *name == n).unwrap().1).unwrap();
    assert_eq!(get("showing")["code"], "K7QM-2XDF");
    assert_eq!(get("showing")["expires_line"], "Expires in 9:41");
    assert_eq!(get("merge")["merge"]["mine_count"], "1,250");
    assert_eq!(get("merge_waiting")["merge"]["waiting"], "Waiting for Mira's phone");
    assert_eq!(get("paired")["title"], "Paired with Mira's phone");
    assert_eq!(get("folder_showing")["body"], "Waiting for your other device…");
    assert_eq!(get("folder_paired")["body"], "Mira's Steam Deck now uses this folder too. Your libraries will match in a few minutes.");
    assert_eq!(get("folder_no_code")["primary"], "Try again");
}

#[test]
fn a_scene_without_a_code_shows_none_and_no_scene_carries_a_key() {
    for (name, text) in rendered() {
        assert!(!text.to_lowercase().contains("moth-key"), "{name}");
        let v: Value = serde_json::from_str(&text).unwrap();
        if !["showing", "expired", "folder_showing"].contains(&name) {
            assert!(v["code"].is_null(), "{name} shows a code");
        }
    }
}
