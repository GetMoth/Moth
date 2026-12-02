//! The one place a problem report leaves the device. The endpoint is a single constant; tests point
//! `post_to` at a local stub server. A failure carries no URL, header or body text, only a status
//! or "unreachable". See src-tauri/README.md "Error catalog and reports".

use std::time::Duration;

use moth_core::error_catalog::{send_outcome, SendOutcome};
use moth_core::i18n::Lang;

pub const ENDPOINT: &str = "https://reports.getmoth.app/v1/report";
const TIMEOUT: Duration = Duration::from_secs(20);

pub fn post(lang: Lang, json: &str) -> SendOutcome {
    post_to(lang, ENDPOINT, json)
}

pub fn post_to(lang: Lang, url: &str, json: &str) -> SendOutcome {
    let client = match reqwest::blocking::Client::builder().timeout(TIMEOUT).redirect(reqwest::redirect::Policy::none()).build() {
        Ok(c) => c,
        Err(_) => return send_outcome(lang, None, None, None),
    };
    let response = client.post(url).header(reqwest::header::CONTENT_TYPE, "application/json").body(json.to_string()).send();
    let Ok(response) = response else { return send_outcome(lang, None, None, None) };
    let status = response.status().as_u16();
    let body: serde_json::Value = crate::bounded::json(response, crate::bounded::OWN_SERVER).unwrap_or_default();
    let report_id = body["report_id"].as_str().map(str::to_string);
    let issue = body["issue_number"].as_u64();
    send_outcome(lang, Some(status), report_id, issue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::error_catalog::SendResult;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn stub(status: &str, body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/report", listener.local_addr().unwrap());
        let status = status.to_string();
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = s.read(&mut buf).unwrap();
                seen.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&seen).to_string();
                if let Some(at) = text.find("\r\n\r\n") {
                    let len = text[..at].to_lowercase().split("content-length: ").nth(1).and_then(|r| r.split("\r\n").next()).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
                    if seen.len() >= at + 4 + len {
                        break;
                    }
                }
            }
            let reply = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            s.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&seen).to_string()
        });
        (url, handle)
    }

    #[test]
    fn a_created_report_with_an_issue_is_sent_and_the_body_is_posted_as_json() {
        let (url, seen) = stub("201 Created", r#"{"report_id":"r1","issue_number":42}"#);
        let out = post_to(Lang::English, &url, r#"{"schema_version":1}"#);
        assert_eq!((out.result, out.report_id.as_deref(), out.issue_number), (SendResult::Sent, Some("r1"), Some(42)));
        let request = seen.join().unwrap();
        assert!(request.starts_with("POST /v1/report"), "{request}");
        assert!(request.to_lowercase().contains("content-type: application/json") && request.ends_with(r#"{"schema_version":1}"#));
    }

    #[test]
    fn an_answer_over_16_kb_is_not_read_so_the_sent_report_shows_no_id() {
        let big: &'static str = Box::leak(format!(r#"{{"report_id":"r1","issue_number":42,"pad":"{}"}}"#, "x".repeat(16 << 10)).into_boxed_str());
        let (url, _) = stub("201 Created", big);
        let out = post_to(Lang::English, &url, "{}");
        assert_eq!((out.result, out.report_id, out.issue_number), (SendResult::Sent, None, None));
    }

    #[test]
    fn a_created_report_without_an_id_is_still_sent_and_shows_none() {
        let (url, _) = stub("201 Created", r#"{"ok":true}"#);
        let out = post_to(Lang::English, &url, "{}");
        assert_eq!((out.result, out.report_id, out.issue_number, out.message.as_str()), (SendResult::Sent, None, None, "Thanks. Report saved."));
    }

    #[test]
    fn refusals_use_the_frame_07_wording() {
        for (status, result) in [("413 Payload Too Large", SendResult::TooLarge), ("415 Unsupported Media Type", SendResult::Failed), ("422 Unprocessable Entity", SendResult::Failed), ("429 Too Many Requests", SendResult::RateLimited), ("500 Internal Server Error", SendResult::Failed)] {
            let (url, _) = stub(status, r#"{"error":"x"}"#);
            let out = post_to(Lang::English, &url, "{}");
            assert_eq!(out.result, result, "{status}");
            assert!(out.report_id.is_none());
        }
    }

    #[test]
    fn offline_is_its_own_result() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let out = post_to(Lang::English, &format!("http://127.0.0.1:{port}/v1/report"), "{}");
        assert_eq!(out.result, SendResult::Offline);
        assert_eq!(out.message, "No connection. Save it to a file instead?");
    }
}
