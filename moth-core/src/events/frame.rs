use chacha20poly1305::aead::{Aead, KeyInit, Payload as AeadPayload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use super::chunk::{ChunkError, SyncKey, MAX_CHUNK_BYTES, NONCE_LEN};

pub const CHALLENGE_LEN: usize = 16;
pub const CLIENT_NONCE_LEN: usize = 16;
/// Stands for the client's nonce in the first message, which is sent before the server has read it.
pub const NO_NONCE: [u8; CLIENT_NONCE_LEN] = [0; CLIENT_NONCE_LEN];
pub const MAX_FRAME_BYTES: usize = MAX_CHUNK_BYTES + 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    ToServer,
    ToClient,
}

impl Direction {
    fn tag(self) -> u8 {
        match self {
            Self::ToServer => b'c',
            Self::ToClient => b's',
        }
    }
}

fn aad(challenge: &[u8; CHALLENGE_LEN], client: &[u8; CLIENT_NONCE_LEN], direction: Direction, counter: u64) -> Vec<u8> {
    let mut out = b"moth-lan-2|".to_vec();
    out.extend_from_slice(challenge);
    out.extend_from_slice(client);
    out.push(direction.tag());
    out.extend_from_slice(&counter.to_be_bytes());
    out
}

/// One message on a LAN connection: a fresh nonce followed by the payload sealed under the shared key.
/// The server's challenge, the client's nonce, the direction and a per-direction counter are authenticated, so a frame
/// cannot be replayed on another connection (to either side), bounced back, reordered or dropped unnoticed.
pub fn seal_frame(key: &SyncKey, nonce: [u8; NONCE_LEN], challenge: &[u8; CHALLENGE_LEN], client: &[u8; CLIENT_NONCE_LEN], direction: Direction, counter: u64, payload: &[u8]) -> Result<Vec<u8>, ChunkError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ChunkError::TooBig);
    }
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), AeadPayload { msg: payload, aad: &aad(challenge, client, direction, counter) }).map_err(|_| ChunkError::Decrypt)?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub fn open_frame(key: &SyncKey, challenge: &[u8; CHALLENGE_LEN], client: &[u8; CLIENT_NONCE_LEN], direction: Direction, counter: u64, bytes: &[u8]) -> Result<Vec<u8>, ChunkError> {
    if bytes.len() > MAX_FRAME_BYTES + NONCE_LEN + 16 {
        return Err(ChunkError::TooBig);
    }
    if bytes.len() < NONCE_LEN + 16 {
        return Err(ChunkError::NotAChunk);
    }
    let (nonce, body) = bytes.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    cipher.decrypt(XNonce::from_slice(nonce), AeadPayload { msg: body, aad: &aad(challenge, client, direction, counter) }).map_err(|_| ChunkError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CH: [u8; CHALLENGE_LEN] = [5; CHALLENGE_LEN];

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    const CN: [u8; CLIENT_NONCE_LEN] = [3; CLIENT_NONCE_LEN];

    #[test]
    fn a_frame_opens_only_for_the_same_key_challenge_client_nonce_direction_and_counter() {
        let sealed = seal_frame(&key(1), [9; NONCE_LEN], &CH, &CN, Direction::ToServer, 3, b"hello").unwrap();
        assert_eq!(open_frame(&key(1), &CH, &CN, Direction::ToServer, 3, &sealed).unwrap(), b"hello");
        assert!(open_frame(&key(2), &CH, &CN, Direction::ToServer, 3, &sealed).is_err());
        assert!(open_frame(&key(1), &[6; CHALLENGE_LEN], &CN, Direction::ToServer, 3, &sealed).is_err());
        assert!(open_frame(&key(1), &CH, &[4; CLIENT_NONCE_LEN], Direction::ToServer, 3, &sealed).is_err(), "a recorded exchange does not open for a client with a fresh nonce");
        assert!(open_frame(&key(1), &CH, &NO_NONCE, Direction::ToServer, 3, &sealed).is_err());
        assert!(open_frame(&key(1), &CH, &CN, Direction::ToClient, 3, &sealed).is_err());
        assert!(open_frame(&key(1), &CH, &CN, Direction::ToServer, 4, &sealed).is_err());
    }

    #[test]
    fn short_oversize_and_damaged_frames_are_refused() {
        assert_eq!(open_frame(&key(1), &CH, &CN, Direction::ToServer, 0, b"x"), Err(ChunkError::NotAChunk));
        assert_eq!(open_frame(&key(1), &CH, &CN, Direction::ToServer, 0, &vec![0; MAX_FRAME_BYTES + 1000]), Err(ChunkError::TooBig));
        let mut sealed = seal_frame(&key(1), [9; NONCE_LEN], &CH, &CN, Direction::ToClient, 0, b"hello").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert_eq!(open_frame(&key(1), &CH, &CN, Direction::ToClient, 0, &sealed), Err(ChunkError::Decrypt));
    }
}
