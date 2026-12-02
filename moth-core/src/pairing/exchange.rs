use rand_core::{CryptoRng, Error as RandError, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};

use super::preview::{Counts, DeviceKind};
use crate::events::chunk::{SyncKey, NONCE_LEN};
use crate::events::frame::{open_frame, seal_frame, Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};

pub const PAIR_PROTOCOL: u32 = 2;
const ZERO_CHALLENGE: [u8; CHALLENGE_LEN] = [0; CHALLENGE_LEN];
const ZERO_NONCE: [u8; CLIENT_NONCE_LEN] = [0; CLIENT_NONCE_LEN];
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Offerer,
    Joiner,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairError {
    BadMessage,
    /// The first sealed message did not open: the other side used a different code.
    WrongCode,
    Replay,
    TooBig,
    Protocol,
}

impl std::fmt::Display for PairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BadMessage => "the other device sent something Moth does not understand",
            Self::WrongCode => "the code did not match",
            Self::Replay => "a pairing message arrived out of order",
            Self::TooBig => "a pairing message is too big",
            Self::Protocol => "the other device speaks another pairing version",
        })
    }
}

impl std::error::Error for PairError {}

/// A deterministic, seedable generator for the key exchange, so the exchange can be tested and stays free of the platform's
/// randomness. The seed must come from the operating system's generator.
pub struct SeededRng {
    seed: [u8; 32],
    counter: u64,
}

impl SeededRng {
    pub fn new(seed: [u8; 32]) -> Self {
        Self { seed, counter: 0 }
    }
}

impl RngCore for SeededRng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(32) {
            let mut h = Sha256::new();
            h.update(b"moth-pair-rng");
            h.update(self.seed);
            h.update(self.counter.to_be_bytes());
            self.counter += 1;
            let block = h.finalize();
            chunk.copy_from_slice(&block[..chunk.len()]);
        }
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), RandError> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for SeededRng {}

/// One side of the exchange, waiting for the other's first message.
pub struct Pake {
    state: Spake2<Ed25519Group>,
    role: Role,
}

/// Starts the exchange with the normalised code as the shared password. Returns the state and the message to send.
pub fn start(role: Role, code: &str, seed: [u8; 32]) -> (Pake, Vec<u8>) {
    let password = Password::new(code.as_bytes());
    let id_a = Identity::new(b"moth-pair-offerer");
    let id_b = Identity::new(b"moth-pair-joiner");
    let rng = SeededRng::new(seed);
    let (state, msg) = match role {
        Role::Offerer => Spake2::<Ed25519Group>::start_a_with_rng(&password, &id_a, &id_b, rng),
        Role::Joiner => Spake2::<Ed25519Group>::start_b_with_rng(&password, &id_a, &id_b, rng),
    };
    (Pake { state, role }, msg)
}

impl Pake {
    /// Mixes in the other side's message. A wrong code does not fail here; it shows as the first sealed message not opening.
    pub fn finish(self, peer: &[u8]) -> Result<Channel, PairError> {
        let shared = self.state.finish(peer).map_err(|_| PairError::BadMessage)?;
        let mut h = Sha256::new();
        h.update(b"moth-pair-channel-v1");
        h.update(&shared);
        let key = SyncKey::from_bytes(h.finalize().into());
        let (send, recv) = match self.role {
            Role::Offerer => (Direction::ToClient, Direction::ToServer),
            Role::Joiner => (Direction::ToServer, Direction::ToClient),
        };
        Ok(Channel { key, send, recv, sent: 0, received: 0 })
    }
}

/// What the two devices say to each other once the exchange has made a channel. Everything is sealed.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Hello { proto: u32, name: String, kind: DeviceKind, device: String, keyed: bool, nonce: String, counts: Counts },
    Combine,
    Cancel,
    AlreadyPaired,
    Proof { mac: String },
    Key { code: String },
    Done,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Key { .. } => f.write_str("Key(..)"),
            Self::Hello { name, kind, counts, .. } => write!(f, "Hello({name}, {kind:?}, {counts:?})"),
            Self::Combine => f.write_str("Combine"),
            Self::Cancel => f.write_str("Cancel"),
            Self::AlreadyPaired => f.write_str("AlreadyPaired"),
            Self::Proof { .. } => f.write_str("Proof(..)"),
            Self::Done => f.write_str("Done"),
        }
    }
}

/// The sealed channel: directional counters stop a recorded message being replayed, reflected or reordered.
pub struct Channel {
    key: SyncKey,
    send: Direction,
    recv: Direction,
    sent: u64,
    received: u64,
}

impl Channel {
    /// A value both ends of this session derive and nobody else can: ties a later proof to this session.
    pub fn binding(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"moth-pair-binding-v2");
        h.update(self.key.as_bytes());
        h.finalize().into()
    }

    pub fn seal(&mut self, nonce: [u8; NONCE_LEN], message: &Message) -> Result<Vec<u8>, PairError> {
        let body = serde_json::to_vec(message).map_err(|_| PairError::BadMessage)?;
        if body.len() > MAX_MESSAGE_BYTES {
            return Err(PairError::TooBig);
        }
        let out = seal_frame(&self.key, nonce, &ZERO_CHALLENGE, &ZERO_NONCE, self.send, self.sent, &body).map_err(|_| PairError::BadMessage)?;
        self.sent += 1;
        Ok(out)
    }

    pub fn open(&mut self, bytes: &[u8]) -> Result<Message, PairError> {
        if bytes.len() > MAX_MESSAGE_BYTES + NONCE_LEN + 16 {
            return Err(PairError::TooBig);
        }
        let first = self.received == 0;
        let body = open_frame(&self.key, &ZERO_CHALLENGE, &ZERO_NONCE, self.recv, self.received, bytes).map_err(|_| if first { PairError::WrongCode } else { PairError::Replay })?;
        self.received += 1;
        serde_json::from_slice(&body).map_err(|_| PairError::BadMessage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(name: &str) -> Message {
        Message::Hello { proto: PAIR_PROTOCOL, name: name.into(), kind: DeviceKind::Pc, device: "d1".into(), keyed: false, nonce: String::new(), counts: Counts { games: 3, sessions: 4, devices: 1 } }
    }

    fn pair(code_a: &str, code_b: &str) -> (Channel, Channel) {
        let (pa, ma) = start(Role::Offerer, code_a, [1; 32]);
        let (pb, mb) = start(Role::Joiner, code_b, [2; 32]);
        (pa.finish(&mb).unwrap(), pb.finish(&ma).unwrap())
    }

    #[test]
    fn the_same_code_makes_a_channel_both_ways() {
        let (mut a, mut b) = pair("K7QM2XDF", "K7QM2XDF");
        let sealed = a.seal([1; NONCE_LEN], &hello("Mira's PC")).unwrap();
        assert_eq!(b.open(&sealed).unwrap(), hello("Mira's PC"));
        let back = b.seal([2; NONCE_LEN], &Message::Combine).unwrap();
        assert_eq!(a.open(&back).unwrap(), Message::Combine);
    }

    #[test]
    fn a_wrong_code_makes_nothing_readable() {
        let (mut a, mut b) = pair("K7QM2XDF", "K7QM2XDG");
        let sealed = a.seal([1; NONCE_LEN], &hello("Mira's PC")).unwrap();
        assert_eq!(b.open(&sealed), Err(PairError::WrongCode));
    }

    #[test]
    fn messages_cannot_be_replayed_reflected_or_reordered() {
        let (mut a, mut b) = pair("K7QM2XDF", "K7QM2XDF");
        let one = a.seal([1; NONCE_LEN], &Message::Combine).unwrap();
        let two = a.seal([2; NONCE_LEN], &Message::Cancel).unwrap();
        assert_eq!(b.open(&two), Err(PairError::WrongCode), "out of order (and first)");
        let (mut a, mut b) = pair("K7QM2XDF", "K7QM2XDF");
        let one2 = a.seal([1; NONCE_LEN], &Message::Combine).unwrap();
        assert!(b.open(&one2).is_ok());
        assert_eq!(b.open(&one2), Err(PairError::Replay));
        assert!(a.open(&one2).is_err(), "bounced back to its sender");
        let _ = one;
    }

    #[test]
    fn both_ends_derive_the_same_binding_and_other_sessions_differ() {
        let (a, b) = pair("K7QM2XDF", "K7QM2XDF");
        assert_eq!(a.binding(), b.binding());
        let (c, _) = pair("K7QM2XDG", "K7QM2XDG");
        assert_ne!(a.binding(), c.binding());
    }

    #[test]
    fn the_key_never_shows_in_debug_output() {
        let key = Message::Key { code: "deadbeef".into() };
        assert!(!format!("{key:?}").contains("deadbeef"));
    }

    #[test]
    fn the_seeded_generator_is_deterministic_and_seed_dependent() {
        let (mut a, mut b, mut c) = (SeededRng::new([1; 32]), SeededRng::new([1; 32]), SeededRng::new([2; 32]));
        let (x, y, z) = (a.next_u64(), b.next_u64(), c.next_u64());
        assert_eq!(x, y);
        assert_ne!(x, z);
    }

    #[test]
    fn a_garbled_first_message_is_refused() {
        let (p, _) = start(Role::Joiner, "K7QM2XDF", [3; 32]);
        assert!(p.finish(&[1, 2, 3]).is_err());
    }
}
