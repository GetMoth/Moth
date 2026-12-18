use std::collections::HashSet;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};

use super::exchange::{start, Channel, Message, PairError, Role, PAIR_PROTOCOL};
use super::offer::{Offer, OfferRefusal, OFFER_TTL_SECS};
use super::preview::{Counts, DeviceKind};
use crate::events::chunk::NONCE_LEN;

pub const FOLDER_PAIR_DIR: &str = "moth-pair";
pub const FOLDER_PAIR_VERSION: u32 = 1;
pub const ANSWER_GRACE_SECS: i64 = 120;
pub const CLOCK_SKEW_SECS: i64 = 24 * 3600;
pub const MAX_PAIR_FILE_BYTES: usize = 64 * 1024;
pub const PAIR_ID_LEN: usize = 16;

/// One file in the shared folder's `moth-pair` directory. Nothing in it is the code or a key: the SPAKE2 messages
/// and the sealed parts are all a reader of the folder sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "file", rename_all = "snake_case")]
pub enum PairFile {
    Offer { v: u32, offer: String, device: String, expires_at: i64, pake: String },
    Join { v: u32, offer: String, join: String, expires_at: i64, pake: String, hello: String },
    Answer { v: u32, join: String, expires_at: i64, answer: Answer },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Answer {
    Key { hello: String, key: String },
    Wrong,
    Closed,
    Cancelled,
}

impl PairFile {
    /// A file's bytes, when they are a pairing file of this version, not too big, and named by ids `pair_id` could have made: the ids go into file names.
    pub fn parse(bytes: &[u8]) -> Option<PairFile> {
        if bytes.len() > MAX_PAIR_FILE_BYTES {
            return None;
        }
        let file: PairFile = serde_json::from_slice(bytes).ok()?;
        (file.version() == FOLDER_PAIR_VERSION && file.ids().iter().all(|id| is_pair_id(id))).then_some(file)
    }

    fn ids(&self) -> Vec<&str> {
        match self {
            Self::Offer { offer, .. } => vec![offer],
            Self::Join { offer, join, .. } => vec![offer, join],
            Self::Answer { join, .. } => vec![join],
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    fn version(&self) -> u32 {
        match self {
            Self::Offer { v, .. } | Self::Join { v, .. } | Self::Answer { v, .. } => *v,
        }
    }

    pub fn expires_at(&self) -> i64 {
        match self {
            Self::Offer { expires_at, .. } | Self::Join { expires_at, .. } | Self::Answer { expires_at, .. } => *expires_at,
        }
    }

    /// The name it is written under; a copy a sync tool makes keeps the prefix, and the content says which one it is.
    pub fn file_name(&self) -> String {
        match self {
            Self::Offer { offer, .. } => format!("offer-{offer}.json"),
            Self::Join { join, .. } => format!("join-{join}.json"),
            Self::Answer { join, .. } => format!("answer-{join}.json"),
        }
    }

    /// Left behind by an attempt that ended long enough ago that nobody can still be waiting on it.
    pub fn is_stale(&self, now: i64) -> bool {
        self.expires_at().saturating_add(ANSWER_GRACE_SECS).saturating_add(CLOCK_SKEW_SECS) < now
    }
}

/// Whether a name in the `moth-pair` directory can be a pairing file (including a sync tool's renamed copy).
pub fn is_pair_file_name(name: &str) -> bool {
    ["offer-", "join-", "answer-"].iter().any(|p| name.starts_with(p)) && name.ends_with(".json")
}

pub fn pair_id(random: &[u8; PAIR_ID_LEN]) -> String {
    URL_SAFE_NO_PAD.encode(random)
}

fn is_pair_id(text: &str) -> bool {
    dec(text).is_some_and(|bytes| bytes.len() == PAIR_ID_LEN)
}

fn enc(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn dec(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Who a device says it is, sent sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPeer {
    pub device: String,
    pub name: String,
    pub kind: DeviceKind,
}

impl FolderPeer {
    fn hello(&self) -> Message {
        Message::Hello { proto: PAIR_PROTOCOL, name: self.name.clone(), kind: self.kind, device: self.device.clone(), keyed: true, nonce: String::new(), counts: Counts { games: 0, sessions: 0, devices: 0 } }
    }

    fn from_hello(message: Message) -> Option<FolderPeer> {
        match message {
            Message::Hello { proto: PAIR_PROTOCOL, name, kind, device, .. } => Some(FolderPeer { device, name, kind }),
            _ => None,
        }
    }
}

/// What answering one join file did on the showing device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowEvent {
    Paired(FolderPeer),
    /// The code was wrong; a try was spent.
    Wrong,
    /// Not readable as a join; no try was spent.
    Garbled,
    Refused(OfferRefusal),
}

/// The showing device's side: the code, its tries and expiry, and the join files already answered.
pub struct FolderShow {
    code: String,
    id: String,
    device: String,
    seed: [u8; 32],
    offer: Offer,
    expires_at: i64,
    seen: HashSet<String>,
}

impl FolderShow {
    /// `seed` must come from the operating system's generator; the SPAKE2 state is made again from it for every join,
    /// so each join meets the same offer message.
    pub fn new(code: String, id: [u8; PAIR_ID_LEN], device: String, seed: [u8; 32], now: i64) -> Self {
        Self { code, id: pair_id(&id), device, seed, offer: Offer::new(now), expires_at: now + OFFER_TTL_SECS, seen: HashSet::new() }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn seconds_left(&self, now: i64) -> i64 {
        self.offer.seconds_left(now)
    }

    pub fn may_try(&self, now: i64) -> Result<(), OfferRefusal> {
        self.offer.may_try(now)
    }

    pub fn offer_file(&self) -> PairFile {
        let (_, pake) = start(Role::Offerer, &self.code, self.seed);
        PairFile::Offer { v: FOLDER_PAIR_VERSION, offer: self.id.clone(), device: self.device.clone(), expires_at: self.expires_at, pake: enc(&pake) }
    }

    /// Answers a join file meant for this code, once per join id; `None` for anything else or a copy already answered.
    pub fn answer(&mut self, file: &PairFile, me: &FolderPeer, key_code: &str, nonces: [[u8; NONCE_LEN]; 2], now: i64) -> Option<(PairFile, ShowEvent)> {
        let PairFile::Join { offer, join, pake, hello, .. } = file else { return None };
        if *offer != self.id || !self.seen.insert(join.clone()) {
            return None;
        }
        let expires_at = self.expires_at;
        let reply = |answer: Answer, event: ShowEvent| Some((PairFile::Answer { v: FOLDER_PAIR_VERSION, join: join.clone(), expires_at, answer }, event));
        if let Err(refusal) = self.offer.may_try(now) {
            return reply(Answer::Closed, ShowEvent::Refused(refusal));
        }
        let (state, _) = start(Role::Offerer, &self.code, self.seed);
        let Some(mut channel) = dec(pake).and_then(|p| state.finish(&p).ok()) else { return reply(Answer::Wrong, ShowEvent::Garbled) };
        let Some(sealed) = dec(hello) else { return reply(Answer::Wrong, ShowEvent::Garbled) };
        let peer = match channel.open(&sealed) {
            Err(PairError::WrongCode) => {
                self.offer.wrong_try();
                return reply(Answer::Wrong, ShowEvent::Wrong);
            }
            Err(_) => return reply(Answer::Wrong, ShowEvent::Garbled),
            Ok(message) => match FolderPeer::from_hello(message) {
                Some(peer) => peer,
                None => return reply(Answer::Wrong, ShowEvent::Garbled),
            },
        };
        let (Ok(hello), Ok(key)) = (channel.seal(nonces[0], &me.hello()), channel.seal(nonces[1], &Message::Key { code: key_code.to_string() })) else {
            return reply(Answer::Wrong, ShowEvent::Garbled);
        };
        self.offer.use_up();
        reply(Answer::Key { hello: enc(&hello), key: enc(&key) }, ShowEvent::Paired(peer))
    }

    /// The answer to a join still waiting when the code is cancelled.
    pub fn cancelled(&mut self, file: &PairFile) -> Option<PairFile> {
        let PairFile::Join { offer, join, .. } = file else { return None };
        (*offer == self.id && self.seen.insert(join.clone())).then(|| PairFile::Answer { v: FOLDER_PAIR_VERSION, join: join.clone(), expires_at: self.expires_at, answer: Answer::Cancelled })
    }
}

/// Why the joining device found no code to join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoOffer {
    /// Nothing in the folder yet (the other device has not shown a code, or the sync tool has not brought it).
    None,
    /// Only codes that have run out.
    Expired,
    /// Only this device's own code.
    OwnCode,
}

/// The code to join among the offer files read: the newest live one from another device.
pub fn pick_offer<'a>(files: &'a [PairFile], own_device: &str, now: i64) -> Result<&'a PairFile, NoOffer> {
    let offers: Vec<&PairFile> = files.iter().filter(|f| matches!(f, PairFile::Offer { .. })).collect();
    let others: Vec<&PairFile> = offers.iter().copied().filter(|f| !matches!(f, PairFile::Offer { device, .. } if device == own_device)).collect();
    if let Some(best) = others.iter().copied().filter(|f| f.expires_at().saturating_add(CLOCK_SKEW_SECS) > now).max_by_key(|f| f.expires_at()) {
        return Ok(best);
    }
    if !others.is_empty() {
        return Err(NoOffer::Expired);
    }
    if offers.iter().any(|f| f.expires_at() > now) {
        return Err(NoOffer::OwnCode);
    }
    Err(NoOffer::None)
}

/// How a join ended, read from the showing device's answer.
pub enum JoinEnd {
    Paired { peer: FolderPeer, key: String },
    Wrong,
    Closed,
    Cancelled,
}

impl std::fmt::Debug for JoinEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Paired { peer, .. } => write!(f, "Paired({peer:?}, ..)"),
            Self::Wrong => f.write_str("Wrong"),
            Self::Closed => f.write_str("Closed"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// The joining device's side, waiting for the answer to its join file.
pub struct FolderJoin {
    join: String,
    channel: Channel,
    joined_at: i64,
}

/// Joins an offer with the typed (normalised) code. Returns the waiting side and the join file to write.
pub fn join(offer: &PairFile, code: &str, id: [u8; PAIR_ID_LEN], seed: [u8; 32], me: &FolderPeer, nonce: [u8; NONCE_LEN], now: i64) -> Result<(FolderJoin, PairFile), PairError> {
    let PairFile::Offer { offer, expires_at, pake, .. } = offer else { return Err(PairError::BadMessage) };
    let (state, mine) = start(Role::Joiner, code, seed);
    let mut channel = state.finish(&dec(pake).ok_or(PairError::BadMessage)?)?;
    let hello = channel.seal(nonce, &me.hello())?;
    let join = pair_id(&id);
    let file = PairFile::Join { v: FOLDER_PAIR_VERSION, offer: offer.clone(), join: join.clone(), expires_at: *expires_at, pake: enc(&mine), hello: enc(&hello) };
    Ok((FolderJoin { join, channel, joined_at: now }, file))
}

impl FolderJoin {
    pub fn id(&self) -> &str {
        &self.join
    }

    /// Past the grace a slow sync tool gets from when this device joined: no answer is coming.
    pub fn gave_up(&self, now: i64) -> bool {
        self.joined_at.saturating_add(ANSWER_GRACE_SECS) < now
    }

    /// Reads an answer file; `None` when it answers another join. A key that does not open reads as wrong.
    pub fn read(&mut self, file: &PairFile) -> Option<JoinEnd> {
        let PairFile::Answer { join, answer, .. } = file else { return None };
        if *join != self.join {
            return None;
        }
        Some(match answer {
            Answer::Wrong => JoinEnd::Wrong,
            Answer::Closed => JoinEnd::Closed,
            Answer::Cancelled => JoinEnd::Cancelled,
            Answer::Key { hello, key } => {
                let mut open = |text: &str| dec(text).and_then(|b| self.channel.open(&b).ok());
                match (open(hello).and_then(FolderPeer::from_hello), open(key)) {
                    (Some(peer), Some(Message::Key { code })) => JoinEnd::Paired { peer, key: code },
                    _ => JoinEnd::Wrong,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "K7QM2XDF";
    const KEY: &str = "moth-key-secret-material";

    fn device(id: &str, name: &str) -> FolderPeer {
        FolderPeer { device: id.into(), name: name.into(), kind: DeviceKind::Pc }
    }

    fn shower(now: i64) -> FolderShow {
        FolderShow::new(CODE.into(), [7; PAIR_ID_LEN], "da".into(), [1; 32], now)
    }

    fn joined(offer: &PairFile, code: &str, n: u8) -> (FolderJoin, PairFile) {
        joined_at(offer, code, n, 0)
    }

    fn joined_at(offer: &PairFile, code: &str, n: u8, now: i64) -> (FolderJoin, PairFile) {
        join(offer, code, [n; PAIR_ID_LEN], [n; 32], &device("db", "Mira's Deck"), [n; NONCE_LEN], now).unwrap()
    }

    fn answer(a: &mut FolderShow, file: &PairFile, now: i64) -> Option<(PairFile, ShowEvent)> {
        a.answer(file, &device("da", "Mira's PC"), KEY, [[3; NONCE_LEN], [4; NONCE_LEN]], now)
    }

    fn through_disk(file: &PairFile) -> PairFile {
        PairFile::parse(&file.to_bytes()).unwrap()
    }

    #[test]
    fn the_joiner_ends_holding_the_showing_devices_key_and_the_files_hold_neither_code_nor_key() {
        let mut a = shower(1000);
        let offer = through_disk(&a.offer_file());
        let picked = pick_offer(std::slice::from_ref(&offer), "db", 1010).unwrap();
        let (mut b, join_file) = joined(picked, CODE, 2);
        let (reply, event) = answer(&mut a, &through_disk(&join_file), 1020).unwrap();
        assert_eq!(event, ShowEvent::Paired(device("db", "Mira's Deck")));
        match b.read(&through_disk(&reply)) {
            Some(JoinEnd::Paired { peer, key }) => assert_eq!((peer, key.as_str()), (device("da", "Mira's PC"), KEY)),
            other => panic!("{other:?}"),
        }
        for file in [&offer, &join_file, &reply] {
            let text = String::from_utf8(file.to_bytes()).unwrap();
            assert!(!text.contains(CODE) && !text.contains(&super::super::display(CODE)) && !text.contains(KEY) && !text.contains("Mira"), "{text}");
        }
        assert_eq!(answer(&mut a, &join_file, 1021), None, "a sync tool's second copy is answered once");
        let (_, again) = joined(&offer, CODE, 5);
        assert!(matches!(answer(&mut a, &again, 1022), Some((_, ShowEvent::Refused(OfferRefusal::Dead)))), "a code works once");
    }

    #[test]
    fn a_wrong_code_spends_a_try_and_five_close_the_code() {
        let mut a = shower(0);
        let offer = a.offer_file();
        for n in 0..5 {
            let (mut b, file) = joined(&offer, "K7QM2XDG", 10 + n);
            let (reply, event) = answer(&mut a, &file, 1).unwrap();
            assert_eq!(event, ShowEvent::Wrong);
            assert!(matches!(b.read(&reply), Some(JoinEnd::Wrong)));
        }
        assert_eq!(a.may_try(1), Err(OfferRefusal::Dead));
        let (mut b, file) = joined(&offer, CODE, 20);
        let (reply, event) = answer(&mut a, &file, 1).unwrap();
        assert_eq!(event, ShowEvent::Refused(OfferRefusal::Dead));
        assert!(matches!(b.read(&reply), Some(JoinEnd::Closed)));
    }

    #[test]
    fn a_garbled_join_spends_no_try_and_a_forged_answer_reads_as_wrong() {
        let mut a = shower(0);
        let offer = a.offer_file();
        let (_, mut file) = joined(&offer, CODE, 2);
        if let PairFile::Join { hello, .. } = &mut file {
            *hello = "!!".into();
        }
        assert_eq!(answer(&mut a, &file, 1).map(|r| r.1), Some(ShowEvent::Garbled));
        let (mut b, file) = joined(&offer, CODE, 3);
        let mut mallory = FolderShow::new("ZZZZZZZZ".into(), [7; PAIR_ID_LEN], "da".into(), [9; 32], 0);
        let forged = PairFile::Answer { v: FOLDER_PAIR_VERSION, join: b.id().into(), expires_at: 600, answer: Answer::Key { hello: "AAAA".into(), key: "AAAA".into() } };
        assert!(matches!(b.read(&forged), Some(JoinEnd::Wrong)));
        assert_eq!(mallory.answer(&file, &device("dm", "M"), KEY, [[1; NONCE_LEN]; 2], 1).map(|r| r.1), Some(ShowEvent::Wrong));
        assert_eq!(a.may_try(1), Ok(()));
    }

    #[test]
    fn an_expired_code_is_refused_on_both_sides_and_leftovers_are_told_apart() {
        let mut a = shower(0);
        let offer = a.offer_file();
        assert_eq!(pick_offer(std::slice::from_ref(&offer), "db", OFFER_TTL_SECS + CLOCK_SKEW_SECS).map(|_| ()), Err(NoOffer::Expired));
        assert_eq!(pick_offer(std::slice::from_ref(&offer), "da", 1).map(|_| ()), Err(NoOffer::OwnCode));
        assert_eq!(pick_offer(&[], "db", 1).map(|_| ()), Err(NoOffer::None));
        let (mut b, file) = joined(&offer, CODE, 2);
        let (reply, event) = answer(&mut a, &file, OFFER_TTL_SECS).unwrap();
        assert_eq!(event, ShowEvent::Refused(OfferRefusal::Expired));
        assert!(matches!(b.read(&reply), Some(JoinEnd::Closed)));
        assert!(!b.gave_up(ANSWER_GRACE_SECS) && b.gave_up(ANSWER_GRACE_SECS + 1));
        assert!(!offer.is_stale(OFFER_TTL_SECS + ANSWER_GRACE_SECS + CLOCK_SKEW_SECS) && offer.is_stale(OFFER_TTL_SECS + ANSWER_GRACE_SECS + CLOCK_SKEW_SECS + 1));
        let newer = FolderShow::new(CODE.into(), [8; PAIR_ID_LEN], "dc".into(), [2; 32], 100).offer_file();
        assert_eq!(pick_offer(&[offer.clone(), newer.clone()], "db", 200), Ok(&newer), "the newest live code wins over an old attempt's");
    }

    #[test]
    fn only_pairing_files_of_this_version_parse() {
        assert!(is_pair_file_name("offer-abc.json") && is_pair_file_name("join-abc (conflicted copy).json") && !is_pair_file_name("devices"));
        assert_eq!(PairFile::parse(br#"{"file":"answer","v":2,"join":"x","expires_at":1,"answer":{"result":"wrong"}}"#), None);
        assert_eq!(PairFile::parse(&vec![b' '; MAX_PAIR_FILE_BYTES + 1]), None);
        let answer = |join: &str| PairFile::Answer { v: FOLDER_PAIR_VERSION, join: join.into(), expires_at: 1, answer: Answer::Wrong }.to_bytes();
        assert!(PairFile::parse(&answer(&pair_id(&[255; PAIR_ID_LEN]))).is_some());
        assert!(["x", "", "../../../settings", "AAAAAAAAAAAAAAAAAAAA/w"].iter().all(|id| PairFile::parse(&answer(id)).is_none()), "an id goes into a file name");
    }

    #[test]
    fn a_joiner_with_a_fast_clock_still_picks_the_offer_while_the_shower_still_expires_it() {
        let mut a = shower(0);
        let offer = a.offer_file();
        assert_eq!(pick_offer(std::slice::from_ref(&offer), "db", 900), Ok(&offer));
        assert_eq!(pick_offer(std::slice::from_ref(&offer), "db", 3600), Ok(&offer));
        assert_eq!(pick_offer(std::slice::from_ref(&offer), "db", OFFER_TTL_SECS + CLOCK_SKEW_SECS).map(|_| ()), Err(NoOffer::Expired));
        let (mut b, join_file) = joined_at(&offer, CODE, 2, 900);
        assert!(!b.gave_up(900 + ANSWER_GRACE_SECS) && b.gave_up(900 + ANSWER_GRACE_SECS + 1));
        let (reply, event) = answer(&mut a, &join_file, 10).unwrap();
        assert_eq!(event, ShowEvent::Paired(device("db", "Mira's Deck")));
        assert!(matches!(b.read(&reply), Some(JoinEnd::Paired { .. })));

        let mut expired = shower(0);
        let (mut b2, join2) = joined_at(&expired.offer_file(), CODE, 3, 900);
        let (reply, event) = answer(&mut expired, &join2, OFFER_TTL_SECS).unwrap();
        assert_eq!(event, ShowEvent::Refused(OfferRefusal::Expired));
        assert!(matches!(b2.read(&reply), Some(JoinEnd::Closed)));
    }
}
