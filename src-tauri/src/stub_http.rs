//! A tiny local HTTP server for tests: answers every GET from a closure and logs the request
//! lines. Tests point `SteamNet::base` at it, so no test ever reaches the real network.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

pub struct Stub {
    pub base: String,
    log: Arc<Mutex<Vec<String>>>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    /// Every request seen so far, as `/path?query`.
    pub fn requests(&self) -> Vec<String> {
        self.log.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// Every request's full head (request line and headers), for tests that check where a secret travelled.
    pub fn heads(&self) -> Vec<String> {
        self.heads.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn count(&self, needle: &str) -> usize {
        self.requests().iter().filter(|r| r.contains(needle)).count()
    }
}

fn read_head(conn: &mut std::net::TcpStream) -> Option<(String, String)> {
    let mut buf = [0u8; 4096];
    let mut n = conn.read(&mut buf).ok()?;
    let wanted = String::from_utf8_lossy(&buf[..n]).to_lowercase().split("content-length:").nth(1).and_then(|r| r.split_whitespace().next()?.parse::<usize>().ok());
    if let Some(len) = wanted {
        let head_len = buf[..n].windows(4).position(|w| w == b"\r\n\r\n").map_or(n, |p| p + 4);
        while n < buf.len() && n < head_len + len {
            match conn.read(&mut buf[n..]) {
                Ok(0) | Err(_) => break,
                Ok(m) => n += m,
            }
        }
    }
    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
    let target = head.lines().next()?.split_whitespace().nth(1).map(String::from)?;
    Some((target, head))
}

/// A full answer: any bytes, any content type, and optionally a redirect target.
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub location: Option<String>,
}

impl Answer {
    pub fn image(body: Vec<u8>) -> Answer {
        Answer { status: 200, body, content_type: "image/jpeg", location: None }
    }

    pub fn json(body: &str) -> Answer {
        Answer { status: 200, body: body.as_bytes().to_vec(), content_type: "application/json", location: None }
    }

    pub fn status(status: u16) -> Answer {
        Answer { status, body: Vec::new(), content_type: "application/json", location: None }
    }

    pub fn redirect(to: &str) -> Answer {
        Answer { status: 302, body: Vec::new(), content_type: "text/plain", location: Some(to.to_string()) }
    }
}

fn reply(conn: &mut std::net::TcpStream, answer: &Answer) {
    let location = answer.location.as_ref().map(|l| format!("Location: {l}\r\n")).unwrap_or_default();
    let head = format!("HTTP/1.1 {} X\r\nContent-Type: {}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n", answer.status, answer.content_type, answer.body.len());
    let _ = conn.write_all(head.as_bytes());
    let _ = conn.write_all(&answer.body);
}

/// `answer` gets the request target and returns the status and JSON body.
pub fn serve(answer: impl Fn(&str) -> (u16, String) + Send + Sync + 'static) -> Stub {
    serve_raw(move |target| {
        let (status, body) = answer(target);
        Answer { status, ..Answer::json(&body) }
    })
}

/// Like `serve`, with control over the bytes, the content type and redirects.
pub fn serve_raw(answer: impl Fn(&str) -> Answer + Send + Sync + 'static) -> Stub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    let log = Arc::new(Mutex::new(vec![]));
    let heads = Arc::new(Mutex::new(vec![]));
    let (seen, seen_heads, answer) = (log.clone(), heads.clone(), Arc::new(answer));
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let (seen, seen_heads, answer) = (seen.clone(), seen_heads.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut conn = conn;
                let Some((target, head)) = read_head(&mut conn) else { return };
                if let Ok(mut l) = seen.lock() {
                    l.push(target.clone());
                }
                if let Ok(mut l) = seen_heads.lock() {
                    l.push(head);
                }
                reply(&mut conn, &answer(&target));
            });
        }
    });
    Stub { base, log, heads }
}
