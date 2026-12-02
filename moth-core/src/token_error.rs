//! A token endpoint's refusal as text that is safe to show and log. See src-tauri/README.md
//! "Store login window".

use serde_json::Value;

pub const MAX_BODY_BYTES: usize = 4096;
const MAX_FIELD_CHARS: usize = 120;
const REMOVED: &str = "[removed]";

fn safe_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | ',' | ':' | '\'' | '(' | ')' | '/' | '-')
}

fn leaks(text: &str, secrets: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    secrets.iter().any(|s| !s.is_empty() && text.contains(s)) || lower.contains("access_token") || lower.contains("refresh_token")
}

fn clean(text: &str, secrets: &[&str]) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if leaks(text, secrets) {
        return Some(REMOVED.to_string());
    }
    let shown: String = text.chars().take(MAX_FIELD_CHARS).map(|c| if safe_char(c) { c } else { '?' }).collect();
    Some(if leaks(&shown, secrets) { REMOVED.to_string() } else { shown })
}

fn field(json: &Value, names: &[&str], secrets: &[&str]) -> Option<String> {
    names.iter().find_map(|n| json.get(n).and_then(Value::as_str)).and_then(|s| clean(s, secrets))
}

/// `status` is the HTTP status as text (`400 Bad Request`). `body` is whatever the endpoint sent,
/// of which only the first `MAX_BODY_BYTES` count. `secrets` are the code, the client secret and
/// anything else that must never come back out. A JSON body gives `error` and
/// `error_description` (or `errorMessage`), each cut to 120 characters, restricted to a safe
/// alphabet and replaced by `[removed]` when it holds a secret or a token name; any other body
/// gives the status alone.
pub fn token_error_reason(status: &str, body: &[u8], secrets: &[&str]) -> String {
    let body = &body[..body.len().min(MAX_BODY_BYTES)];
    let json: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let error = field(&json, &["error"], secrets);
    let description = field(&json, &["error_description", "errorMessage"], secrets);
    match (error, description) {
        (Some(e), Some(d)) => format!("HTTP {status} ({e}: {d})"),
        (Some(t), None) | (None, Some(t)) => format!("HTTP {status} ({t})"),
        (None, None) => format!("HTTP {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "400 Bad Request";

    #[test]
    fn a_normal_oauth_body_gives_the_error_and_its_description() {
        let body = br#"{"error":"invalid_grant","error_description":"Authorization code has expired"}"#;
        assert_eq!(token_error_reason(STATUS, body, &["c0de"]), "HTTP 400 Bad Request (invalid_grant: Authorization code has expired)");
    }

    #[test]
    fn epic_style_error_message_counts_as_the_description() {
        let body = br#"{"errorCode":"x","errorMessage":"Sorry the authorization code you supplied was not found"}"#;
        assert_eq!(token_error_reason(STATUS, body, &[]), "HTTP 400 Bad Request (Sorry the authorization code you supplied was not found)");
    }

    #[test]
    fn a_body_that_is_not_json_gives_the_status_alone() {
        assert_eq!(token_error_reason("500 Internal Server Error", b"<html><body>oops c0de</body></html>", &["c0de"]), "HTTP 500 Internal Server Error");
        assert_eq!(token_error_reason(STATUS, b"", &[]), "HTTP 400 Bad Request");
        assert_eq!(token_error_reason(STATUS, br#"{"other":1}"#, &[]), "HTTP 400 Bad Request");
        assert_eq!(token_error_reason(STATUS, br#"{"error":5}"#, &[]), "HTTP 400 Bad Request");
    }

    #[test]
    fn a_huge_body_is_cut_and_a_huge_field_is_shortened() {
        let big = format!(r#"{{"error":"invalid_grant","error_description":"{}"}}"#, "a".repeat(3000));
        let reason = token_error_reason(STATUS, big.as_bytes(), &[]);
        assert_eq!(reason, format!("HTTP 400 Bad Request (invalid_grant: {})", "a".repeat(120)));
        let huge = format!(r#"{{"error":"invalid_grant","padding":"{}"}}"#, "b".repeat(100_000));
        assert_eq!(token_error_reason(STATUS, huge.as_bytes(), &[]), "HTTP 400 Bad Request");
        let late = format!(r#"{{"padding":"{}","error":"late"}}"#, "b".repeat(5000));
        assert_eq!(token_error_reason(STATUS, late.as_bytes(), &[]), "HTTP 400 Bad Request");
    }

    #[test]
    fn a_body_echoing_a_secret_or_a_token_name_is_removed() {
        let code = "abcDEF123-code";
        let body = format!(r#"{{"error":"invalid_grant","error_description":"bad code {code} for client SECRETVALUE"}}"#);
        assert_eq!(token_error_reason(STATUS, body.as_bytes(), &[code, "SECRETVALUE"]), "HTTP 400 Bad Request (invalid_grant: [removed])");
        let tokens = br#"{"error":"x","error_description":"got Refresh_Token=abc"}"#;
        assert_eq!(token_error_reason(STATUS, tokens, &[]), "HTTP 400 Bad Request (x: [removed])");
        let echoed = format!(r#"{{"error":"{code}"}}"#);
        assert_eq!(token_error_reason(STATUS, echoed.as_bytes(), &[code]), "HTTP 400 Bad Request ([removed])");
        let sneaky = format!(r#"{{"error":"e","error_description":"{}{}"}}"#, "x".repeat(110), code);
        assert!(!token_error_reason(STATUS, sneaky.as_bytes(), &[code]).contains("abcDEF"));
    }

    #[test]
    fn a_secret_that_is_not_a_safe_text_is_still_found_before_cleaning() {
        let body = r#"{"error":"e","error_description":"code é€ here"}"#;
        assert!(token_error_reason(STATUS, body.as_bytes(), &["é€"]).ends_with("(e: [removed])"));
    }

    #[test]
    fn control_characters_newlines_and_unicode_become_question_marks() {
        let body = "{\"error\":\"in\\nvalid\\u0000\\r_grant\",\"error_description\":\"caf\\u00e9 \\u202e <b>x</b> \\\"q\\\" ok (1)/2-3\"}";
        assert_eq!(token_error_reason(STATUS, body.as_bytes(), &[]), "HTTP 400 Bad Request (in?valid??_grant: caf? ? ?b?x?/b? ?q? ok (1)/2-3)");
    }

    #[test]
    fn an_empty_secret_never_matches_and_blank_fields_are_ignored() {
        let body = br#"{"error":"  ","error_description":"fine"}"#;
        assert_eq!(token_error_reason(STATUS, body, &[""]), "HTTP 400 Bad Request (fine)");
    }

    #[test]
    fn the_reason_only_ever_holds_the_safe_alphabet_besides_the_marker() {
        let body = "{\"error\":\"a\\u0007b\",\"error_description\":\"\\ud83d\\ude00 <script>\"}";
        let reason = token_error_reason(STATUS, body.as_bytes(), &[]);
        assert!(reason.chars().all(|c| safe_char(c) || c == '?'), "{reason}");
    }
}
