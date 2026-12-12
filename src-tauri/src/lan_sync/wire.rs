use super::*;

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use moth_core::events::chunk::{SyncKey, NONCE_LEN};
use moth_core::events::frame::{open_frame, seal_frame, Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN, NO_NONCE};
use moth_core::events::lan::{frame_limit, time_left, CONNECTION_WITHIN, HELLO_WITHIN};
use serde_json::Value;

use crate::device_sync::random_bytes;

/// How long one connection may take: the patience for a single read or write, the time a peer has to
/// deliver its hello, and the whole conversation.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) step: Duration,
    pub(crate) hello: Duration,
    pub(crate) total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { step: TIMEOUT, hello: HELLO_WITHIN, total: CONNECTION_WITHIN }
    }
}

pub(crate) struct Wire {
    stream: TcpStream,
    key: SyncKey,
    pub(crate) challenge: [u8; CHALLENGE_LEN],
    client: [u8; CLIENT_NONCE_LEN],
    sending: Direction,
    sent: u64,
    received: u64,
    started: Instant,
    budget: Duration,
    step: Duration,
    proved: bool,
}

impl Wire {
    pub(crate) fn new(stream: TcpStream, key: &SyncKey, challenge: [u8; CHALLENGE_LEN], sending: Direction) -> Result<Self> {
        Self::within(stream, key, challenge, sending, Limits::default())
    }

    pub(crate) fn within(stream: TcpStream, key: &SyncKey, challenge: [u8; CHALLENGE_LEN], sending: Direction, limits: Limits) -> Result<Self> {
        Ok(Self { stream, key: key.clone(), challenge, client: NO_NONCE, sending, sent: 0, received: 0, started: Instant::now(), budget: limits.total, step: limits.step, proved: false })
    }

    pub(crate) fn bind(&mut self, client: [u8; CLIENT_NONCE_LEN]) {
        self.client = client;
    }

    pub(super) fn receiving(&self) -> Direction {
        match self.sending {
            Direction::ToServer => Direction::ToClient,
            Direction::ToClient => Direction::ToServer,
        }
    }

    /// Whether half the connection's time is gone.
    pub(super) fn half_spent(&self) -> bool {
        self.started.elapsed() * 2 >= self.budget
    }

    pub(super) fn patience(&self) -> Result<Duration> {
        time_left(self.budget, self.started.elapsed(), self.step).context("the connection took too long")
    }

    pub(crate) fn fill(&mut self, buf: &mut [u8]) -> Result<()> {
        let mut done = 0;
        while done < buf.len() {
            self.stream.set_read_timeout(Some(self.patience()?))?;
            match self.stream.read(&mut buf[done..]) {
                Ok(0) => anyhow::bail!("the other device closed the connection"),
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => anyhow::bail!("the connection took too long"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn put(&mut self, bytes: &[u8]) -> Result<()> {
        let mut done = 0;
        while done < bytes.len() {
            self.stream.set_write_timeout(Some(self.patience()?))?;
            match self.stream.write(&bytes[done..]) {
                Ok(0) => anyhow::bail!("the other device closed the connection"),
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => anyhow::bail!("the connection took too long"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn send(&mut self, header: &Value, blob: &[u8]) -> Result<()> {
        let head = serde_json::to_vec(header)?;
        let mut payload = (head.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(&head);
        payload.extend_from_slice(blob);
        let frame = seal_frame(&self.key, random_bytes::<NONCE_LEN>(), &self.challenge, &self.client, self.sending, self.sent, &payload).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.sent += 1;
        self.put(&(frame.len() as u32).to_be_bytes())?;
        self.put(&frame)
    }

    /// The first frame is read under the hello's own, shorter deadline and size cap: it is the only one
    /// that arrives before the sender has shown it holds the key.
    pub(crate) fn receive_hello(&mut self, within: Duration) -> Result<(Value, Vec<u8>)> {
        let whole = self.budget;
        self.budget = within.min(whole);
        let first = self.receive();
        self.budget = whole;
        first
    }

    pub(crate) fn receive(&mut self) -> Result<(Value, Vec<u8>)> {
        let mut len = [0u8; 4];
        self.fill(&mut len)?;
        let len = u32::from_be_bytes(len) as usize;
        ensure!(len <= frame_limit(self.proved), "frame too big");
        let mut frame = vec![0u8; len];
        self.fill(&mut frame)?;
        let payload = open_frame(&self.key, &self.challenge, &self.client, self.receiving(), self.received, &frame).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.proved = true;
        self.received += 1;
        ensure!(payload.len() >= 4, "short message");
        let head_len = u32::from_be_bytes(payload[..4].try_into()?) as usize;
        ensure!(payload.len() >= 4 + head_len, "short message");
        let header = serde_json::from_slice(&payload[4..4 + head_len])?;
        Ok((header, payload[4 + head_len..].to_vec()))
    }
}
