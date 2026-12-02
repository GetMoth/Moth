//! Finding the theme key in what the person pasted, typed or loaded from a file: a licence token or a
//! redeem code inside an email, behind a label, in quotes, wrapped over lines or quoted with `>`. When
//! there is none, why not, so the Theme key row can say what to do. Pure: text in, answer out.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

use super::{redeem_code, PREFIX};

/// The most text looked at, in bytes: a key email is a few KB. A key file is read under the same cap.
pub const MAX_PASTE: usize = 64 * 1024;
/// An Ed25519 signature (64 bytes) in unpadded base64url.
const SIG_CHARS: usize = 86;
const SIG_BYTES: usize = 64;
const CODE_LEN: usize = 16;
const CODE_GROUP: usize = 4;

/// The one key found in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// A licence token, clean: no spaces, line breaks or quote markers.
    Token(String),
    /// A redeem code as the licence service wants it (`MOTH-XXXX-XXXX-XXXX-XXXX`).
    Code(String),
}

/// Why no key was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProblem {
    /// Nothing but spaces.
    Empty,
    /// More than `MAX_PASTE` bytes.
    TooLong,
    /// A file's location (`/home/…`, `C:\…`, `~/…`, `file://…`) rather than what is in the file.
    Path,
    /// A licence token with a part missing or cut short.
    CutOff,
    /// Shaped like a redeem code, but the wrong length, letters or groups.
    BadCode,
    /// Two different keys: which one was meant is not guessed.
    Several,
    /// Anything else.
    NotAKey,
}

/// The key in `text`, or why there is none. A text holding the same key twice is that key; two different
/// keys (tokens or codes), or one key and a cut-off token that is not part of it, are `Several`.
pub fn find_key(text: &str) -> Result<Found, KeyProblem> {
    if text.len() > MAX_PASTE {
        return Err(KeyProblem::TooLong);
    }
    if let Some(code) = whole_code(text) {
        return Ok(Found::Code(code));
    }
    let kept = kept(text);
    if kept.is_empty() {
        return Err(KeyProblem::Empty);
    }
    let mut keys: Vec<Found> = Vec::new();
    let mut cut: Vec<String> = Vec::new();
    let mut bad_code = false;
    let (found, spans) = tokens(&kept);
    for piece in found.into_iter().chain(codes(&kept, &spans)) {
        match piece {
            Piece::Key(k) if !keys.contains(&k) => keys.push(k),
            Piece::Key(_) => {}
            Piece::Cut(t) => cut.push(t),
            Piece::BadCode => bad_code = true,
        }
        if keys.len() > 1 {
            return Err(KeyProblem::Several);
        }
    }
    if let Some(key) = keys.pop() {
        let part_of_it = |c: &String| matches!(&key, Found::Token(t) if t.starts_with(c.as_str()));
        return if cut.iter().all(part_of_it) { Ok(key) } else { Err(KeyProblem::Several) };
    }
    if !cut.is_empty() {
        Err(KeyProblem::CutOff)
    } else if bad_code || code_shaped(text) {
        Err(KeyProblem::BadCode)
    } else if path_like(text) {
        Err(KeyProblem::Path)
    } else {
        Err(KeyProblem::NotAKey)
    }
}

/// The whole text as one redeem code (`redeem_code`), except that a `MOTH` followed by a dash or space is
/// always the prefix: `MOTH-ABCD-EFGH-JKMN` is a code missing a group, not the code `M0TH-ABCD-EFGH-JKMN`.
fn whole_code(text: &str) -> Option<String> {
    let t = text.trim();
    let prefixed = t.get(..4).is_some_and(|m| m.eq_ignore_ascii_case("MOTH")) && t[4..].starts_with(|c: char| c == '-' || c.is_whitespace());
    redeem_code(if prefixed { &t[4..] } else { t })
}

enum Piece {
    Key(Found),
    Cut(String),
    BadCode,
}

/// Left out wherever they stand: spaces and line breaks, `>` quote markers, and the invisible characters
/// mail programs put in long words (zero-width spaces and joiners, the byte-order mark, soft hyphens).
fn ignorable(c: char) -> bool {
    c.is_whitespace() || matches!(c, '>' | '\u{00AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

/// The text without ignorable characters, each kept one marked with whether some stood just before it.
fn kept(text: &str) -> Vec<(char, bool)> {
    let mut out = Vec::new();
    let mut gap = false;
    for c in text.chars() {
        if ignorable(c) {
            gap = true;
        } else {
            out.push((c, gap));
            gap = false;
        }
    }
    out
}

fn is_b64(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

fn starts_with(kept: &[(char, bool)], at: usize, word: &str, any_case: bool) -> bool {
    let mut i = at;
    for w in word.chars() {
        match kept.get(i) {
            Some(&(c, _)) if c == w || (any_case && c.eq_ignore_ascii_case(&w)) => i += 1,
            _ => return false,
        }
    }
    true
}

/// Every `MOTH-LICENCE-1.<body>.<signature>` in the text. The body runs to the next dot; the signature
/// is read up to its 86 characters, so a word after the token is never taken into it, and neither part
/// runs into a `MOTH-LICENCE-1` that starts another token. Each scan starts where the last one ended, so
/// the work is one pass over the text. Answers the tokens and where each stood.
fn tokens(kept: &[(char, bool)]) -> (Vec<Piece>, Vec<(usize, usize)>) {
    let mut out = Vec::new();
    let mut spans = Vec::new();
    let part = |j: usize| j < kept.len() && is_b64(kept[j].0) && !(kept[j].0 == 'M' && starts_with(kept, j, PREFIX, false));
    let mut i = 0;
    while i < kept.len() {
        if kept[i].0 != 'M' || !starts_with(kept, i, PREFIX, false) {
            i += 1;
            continue;
        }
        let mut j = i + PREFIX.len();
        let mut token = String::from(PREFIX);
        match kept.get(j) {
            None => {
                out.push(Piece::Cut(token));
                spans.push((i, j));
                break;
            }
            Some(&('.', _)) => {}
            Some(_) => {
                i = j;
                continue;
            }
        }
        token.push('.');
        j += 1;
        let body_from = j;
        while part(j) {
            j += 1;
        }
        let body: String = kept[body_from..j].iter().map(|&(c, _)| c).collect();
        token.push_str(&body);
        if body.is_empty() || kept.get(j).is_none_or(|&(c, _)| c != '.') {
            out.push(Piece::Cut(token));
            spans.push((i, j));
            i = j;
            continue;
        }
        token.push('.');
        j += 1;
        let sig_from = j;
        while j - sig_from < SIG_CHARS && part(j) {
            j += 1;
        }
        let wrapped = kept[sig_from..j].iter().any(|&(_, gap)| gap);
        let mut overlong = false;
        if j - sig_from == SIG_CHARS {
            while kept.get(j).is_some_and(|&(_, gap)| !gap) && part(j) {
                overlong = true;
                j += 1;
            }
        }
        let sig: String = kept[sig_from..j].iter().map(|&(c, _)| c).collect();
        token.push_str(&sig);
        let piece = match (overlong, wrapped) {
            (true, true) => Piece::Cut(token),
            (true, false) => Piece::Key(Found::Token(token)),
            (false, _) if whole(&body, &sig) => Piece::Key(Found::Token(token)),
            (false, _) => Piece::Cut(token),
        };
        out.push(piece);
        spans.push((i, j));
        i = j;
    }
    (out, spans)
}

/// Whether a token's parts are all there: the body decodes to JSON that does not stop short, and the
/// signature decodes to 64 bytes. Whether it is a Moth key is `licence::read`'s question.
fn whole(body: &str, sig: &str) -> bool {
    let Ok(json) = URL_SAFE_NO_PAD.decode(body) else { return false };
    let ends = serde_json::from_slice::<serde::de::IgnoredAny>(&json).map_or_else(|e| !e.is_eof(), |_| true);
    ends && sig.len() == SIG_CHARS && URL_SAFE_NO_PAD.decode(sig).is_ok_and(|s| s.len() == SIG_BYTES)
}

/// Every `MOTH-XXXX-XXXX-XXXX-XXXX` in the text (any case). Groups may be split by a dash or a line
/// break, never inside a group. A `MOTH-` with two or more groups that is not a whole code is `BadCode`;
/// `MOTH-` before a single word ("Moth-themed") is ordinary text. Nothing inside a token (`spans`) is read.
fn codes(kept: &[(char, bool)], spans: &[(usize, usize)]) -> Vec<Piece> {
    let mut out = Vec::new();
    let (mut i, mut next_span) = (0, 0);
    while i + 5 <= kept.len() {
        while spans.get(next_span).is_some_and(|&(_, end)| end <= i) {
            next_span += 1;
        }
        if let Some(&(_, end)) = spans.get(next_span).filter(|&&(from, _)| from <= i) {
            i = end;
            continue;
        }
        let after_word = i > 0 && !kept[i].1 && kept[i - 1].0.is_ascii_alphanumeric();
        if after_word || !starts_with(kept, i, "MOTH-", true) || starts_with(kept, i + 5, "LICENCE", true) {
            i += 1;
            continue;
        }
        let mut j = i + 5;
        let mut code = String::new();
        let mut groups = 1;
        let mut dash = false;
        let mut too_long = false;
        while let Some(&(c, gap)) = kept.get(j) {
            if code.len() == CODE_LEN {
                too_long = !gap && (c.is_ascii_alphanumeric() || c == '-');
                break;
            }
            let boundary = !code.is_empty() && code.len() % CODE_GROUP == 0;
            if c == '-' && boundary && !dash {
                dash = true;
            } else if !c.is_ascii_alphanumeric() {
                break;
            } else if boundary {
                if !dash && !gap {
                    break;
                }
                groups += 1;
                code.push(c);
                dash = false;
            } else if !code.is_empty() && (dash || gap) {
                break;
            } else {
                code.push(c);
            }
            j += 1;
        }
        match (code.len() == CODE_LEN && !too_long).then(|| redeem_code(&code)).flatten() {
            Some(code) => out.push(Piece::Key(Found::Code(code))),
            None if groups > 1 => out.push(Piece::BadCode),
            None => {}
        }
        i = j.max(i + 1);
    }
    out
}

/// The whole text looks like someone typed a code: letters, digits, dashes and spaces only, and either
/// `MOTH` and a dash or space first, three or more short dash-separated groups, or one run of 14 to 18.
fn code_shaped(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ') {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("moth-licence") {
        return false;
    }
    if lower.starts_with("moth-") || lower.starts_with("moth ") {
        return true;
    }
    let groups: Vec<&str> = t.split('-').collect();
    if groups.len() >= 3 {
        return groups.iter().all(|g| (1..=6).contains(&g.trim().len()) && !g.trim().contains(' '));
    }
    !t.contains(['-', ' ']) && (14..=18).contains(&t.len())
}

/// The whole text, on one line and perhaps in quotes, is a file's location: `file:`, `/…`, `~/…`, a
/// drive (`C:\…`), a network share (`\\server\…`), or a bare `….mothlicence` name. Only the text is
/// looked at; nothing is opened.
fn path_like(text: &str) -> bool {
    let t = text.trim();
    let t = ['"', '\''].iter().find_map(|q| t.strip_prefix(*q).and_then(|s| s.strip_suffix(*q))).unwrap_or(t).trim();
    if t.is_empty() || t.contains(['\n', '\r']) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let b = t.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    lower.starts_with("file:") || t.starts_with('/') || t.starts_with("~/") || t.starts_with("~\\") || t.starts_with("\\\\") || drive || lower.ends_with(".mothlicence")
}

#[cfg(test)]
#[path = "paste_tests.rs"]
mod tests;
