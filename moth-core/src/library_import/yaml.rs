//! The YAML Bottles writes, read into a small tree. Bottles saves its files with PyYAML's
//! `safe_dump`: block style, keys sorted, sequences not indented under their key, long scalars
//! folded onto the next lines, and non-ASCII text escaped inside double quotes. This reads that
//! shape plus hand edits that stay close to it (comments, flow collections, block scalars, anchors
//! and aliases). It is not a general YAML reader: no complex keys, no multi-document streams, and
//! tags are skipped rather than applied. Every value is text; `Node::is_true` reads booleans.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Null,
    Str(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The entries of a mapping, none for anything else.
    pub fn entries(&self) -> &[(String, Node)] {
        match self {
            Node::Map(entries) => entries,
            _ => &[],
        }
    }

    /// YAML 1.1 true: `true`, `yes` or `on` in any case.
    pub fn is_true(&self) -> bool {
        self.as_str().is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "true" | "yes" | "on"))
    }
}

/// Nesting deeper than this is refused rather than followed.
const MAX_DEPTH: usize = 64;

/// What anchors and aliases may copy in one document, in nodes plus bytes of text.
const MAX_COPIED: usize = 1 << 20;

/// A node's size (nodes plus bytes of text) and depth.
fn shape(node: &Node) -> (usize, usize) {
    match node {
        Node::Null => (1, 1),
        Node::Str(s) => (1 + s.len(), 1),
        Node::List(items) => items.iter().map(shape).fold((1, 1), |(w, d), (iw, id)| (w + iw, d.max(id + 1))),
        Node::Map(entries) => entries.iter().map(|(k, v)| (k.len(), shape(v))).fold((1, 1), |(w, d), (kw, (vw, vd))| (w + kw + vw, d.max(vd + 1))),
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    indent: usize,
    /// The line after its indentation, trailing spaces removed.
    text: &'a str,
    no: usize,
}

impl Line<'_> {
    fn is_blank(&self) -> bool {
        self.text.is_empty()
    }

    fn is_comment(&self) -> bool {
        self.text.starts_with('#')
    }
}

struct Parser<'a> {
    lines: Vec<Line<'a>>,
    at: usize,
    depth: usize,
    anchors: HashMap<String, Node>,
    /// What anchors and aliases copied so far, as `shape` counts it.
    copied: usize,
}

fn is_seq_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

/// Where a plain key ends: the first `: ` (or a `:` that ends the line) outside quotes.
fn key_colon(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len()).find(|&i| bytes[i] == b':' && (i + 1 == bytes.len() || bytes[i + 1] == b' '))
}

fn quoted_key(text: &str) -> Option<(String, &str)> {
    let quote = text.chars().next()?;
    let (inner, after) = scan_quoted(&text[1..], quote)?;
    let rest = after.trim_start().strip_prefix(':')?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| (unquote(inner, quote), rest.trim_start()))
}

/// A `key: rest` line split, or `None` when the line is not a mapping entry.
fn split_key(text: &str) -> Option<(String, &str)> {
    if text.starts_with('"') || text.starts_with('\'') {
        return quoted_key(text);
    }
    if text.starts_with(['[', '{', '-', '#', '|', '>', '*', '&', '!', '?']) && !text.starts_with("-:") {
        return None;
    }
    let colon = key_colon(text)?;
    Some((text[..colon].trim_end().to_string(), text[colon + 1..].trim_start()))
}

/// The text up to a closing quote (a doubled `''` inside single quotes, a backslash escape inside
/// double quotes) and what follows the quote.
fn scan_quoted(text: &str, quote: char) -> Option<(&str, &str)> {
    close_quote(text, quote, 0).ok().map(|i| (&text[..i], &text[i + 1..]))
}

/// The byte of the closing quote, scanning from byte `from`; else `Err` with the byte to go on
/// from once more text is appended, so a long quote is scanned once, not once per line.
fn close_quote(text: &str, quote: char, from: usize) -> Result<usize, usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        let b = bytes[i];
        if quote == '"' && b == b'\\' {
            i += 2;
            continue;
        }
        if b == quote as u8 {
            if quote == '\'' && bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            return Ok(i);
        }
        i += 1;
    }
    Err(i)
}

/// Folds a multi-line scalar: a single line break becomes a space, each empty line a newline.
/// In double quotes a line ending in an unescaped backslash joins the next line directly.
fn fold(raw: &str, quote: char) -> String {
    let lines: Vec<&str> = raw.split('\n').collect();
    let mut out = String::new();
    let mut breaks = 0usize;
    let mut joined = false;
    for (i, line) in lines.iter().enumerate() {
        let mut line = if i > 0 { line.trim_start() } else { line };
        if i + 1 < lines.len() {
            line = line.trim_end();
        }
        if i > 0 && line.is_empty() && i + 1 < lines.len() {
            breaks += 1;
            continue;
        }
        if i > 0 && !joined {
            if breaks > 0 {
                out.extend(std::iter::repeat_n('\n', breaks));
            } else {
                out.push(' ');
            }
        }
        breaks = 0;
        let trailing = line.len() - line.trim_end_matches('\\').len();
        joined = quote == '"' && i + 1 < lines.len() && trailing % 2 == 1;
        out.push_str(if joined { &line[..line.len() - 1] } else { line });
    }
    out
}

fn hex_char(text: &str) -> Option<char> {
    u32::from_str_radix(text, 16).ok().and_then(char::from_u32)
}

/// A quoted scalar's text: folded, then its escapes read.
fn unquote(raw: &str, quote: char) -> String {
    let folded = fold(raw, quote);
    if quote == '\'' {
        return folded.replace("''", "'");
    }
    let mut out = String::with_capacity(folded.len());
    let mut chars = folded.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = chars.next() else { break };
        let mut take = |n: usize| hex_char(&chars.by_ref().take(n).collect::<String>());
        let decoded = match e {
            '0' => Some('\0'),
            'a' => Some('\u{7}'),
            'b' => Some('\u{8}'),
            't' | '\t' => Some('\t'),
            'n' => Some('\n'),
            'v' => Some('\u{b}'),
            'f' => Some('\u{c}'),
            'r' => Some('\r'),
            'e' => Some('\u{1b}'),
            ' ' => Some(' '),
            '"' => Some('"'),
            '/' => Some('/'),
            '\\' => Some('\\'),
            'N' => Some('\u{85}'),
            '_' => Some('\u{a0}'),
            'L' => Some('\u{2028}'),
            'P' => Some('\u{2029}'),
            'x' => take(2),
            'u' => take(4),
            'U' => take(8),
            other => Some(other),
        };
        out.extend(decoded);
    }
    out
}

/// A plain scalar with a trailing ` # comment` removed.
fn without_comment(text: &str) -> &str {
    text.find(" #").map_or(text, |at| &text[..at]).trim_end()
}

fn plain(text: &str) -> Node {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => Node::Null,
        _ => Node::Str(text.to_string()),
    }
}

/// Anchors (`&name`) and tags (`!tag`) in front of a value, then the value.
fn properties(mut text: &str) -> (Option<&str>, &str) {
    let mut anchor = None;
    loop {
        let word_end = text.find(' ').unwrap_or(text.len());
        if let Some(name) = text.strip_prefix('&') {
            anchor = Some(&name[..word_end - 1]);
        } else if !text.starts_with('!') {
            return (anchor, text);
        }
        text = text[word_end..].trim_start();
    }
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Parser<'a> {
        let lines = text
            .split('\n')
            .enumerate()
            .map(|(i, raw)| {
                let raw = raw.strip_suffix('\r').unwrap_or(raw);
                let body = raw.trim_start_matches(' ');
                Line { indent: raw.len() - body.len(), text: body.trim_end(), no: i + 1 }
            })
            .filter(|l| !(l.indent == 0 && (l.text == "---" || l.text == "..." || l.text.starts_with("%YAML") || l.text.starts_with("%TAG"))))
            .collect();
        Parser { lines, at: 0, depth: 0, anchors: HashMap::new(), copied: 0 }
    }

    /// The next line that holds structure, skipping blank lines and comments.
    fn peek(&mut self) -> Option<Line<'a>> {
        while let Some(line) = self.lines.get(self.at) {
            if !line.is_blank() && !line.is_comment() {
                return Some(*line);
            }
            self.at += 1;
        }
        None
    }

    fn err(line: Line, what: &str) -> String {
        format!("line {}: {what}", line.no)
    }

    fn block(&mut self, indent: usize) -> Result<Node, String> {
        self.depth += 1;
        let Some(line) = self.peek() else { return Ok(Node::Null) };
        if self.depth > MAX_DEPTH {
            return Err(Self::err(line, "nested too deeply"));
        }
        let node = if is_seq_item(line.text) {
            self.seq(indent)
        } else if split_key(line.text).is_some() {
            self.map(indent)
        } else {
            self.at += 1;
            self.inline(indent.saturating_sub(1), line.text, line)
        };
        self.depth -= 1;
        node
    }

    fn map(&mut self, indent: usize) -> Result<Node, String> {
        let mut entries = Vec::new();
        while let Some(line) = self.peek() {
            if line.indent < indent || (line.indent == indent && is_seq_item(line.text)) {
                break;
            }
            if line.indent > indent {
                return Err(Self::err(line, "unexpected indentation"));
            }
            let (key, rest) = split_key(line.text).ok_or_else(|| Self::err(line, "expected a key"))?;
            self.at += 1;
            let value = self.value(indent, rest, line)?;
            entries.push((key, value));
        }
        Ok(Node::Map(entries))
    }

    fn seq(&mut self, indent: usize) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(line) = self.peek() {
            if line.indent != indent || !is_seq_item(line.text) {
                if line.indent > indent {
                    return Err(Self::err(line, "unexpected indentation"));
                }
                break;
            }
            let rest = line.text[1..].trim_start();
            let column = indent + (line.text.len() - rest.len());
            if !rest.is_empty() && (is_seq_item(rest) || split_key(rest).is_some()) {
                self.lines[self.at] = Line { indent: column, text: rest, no: line.no };
                items.push(self.block(column)?);
            } else {
                self.at += 1;
                items.push(self.value(indent, rest, line)?);
            }
        }
        Ok(Node::List(items))
    }

    /// The value after `key:` or `-`: on the same line, or a block on the lines below.
    fn value(&mut self, indent: usize, rest: &str, line: Line) -> Result<Node, String> {
        let (anchor, rest) = properties(rest);
        let node = if rest.is_empty() || rest.starts_with('#') {
            match self.peek() {
                Some(next) if next.indent > indent => self.block(next.indent)?,
                Some(next) if next.indent == indent && is_seq_item(next.text) && split_key(line.text).is_some() => self.seq(indent)?,
                _ => Node::Null,
            }
        } else {
            self.inline(indent, rest, line)?
        };
        if let Some(name) = anchor {
            self.charge((shape(&node).0, 0), line)?;
            self.anchors.insert(name.to_string(), node.clone());
        }
        Ok(node)
    }

    /// Counts a copy an anchor or alias makes (`depth` is how deep an alias's node nests, 0 for an
    /// anchor); too much copied, or an alias that would nest too deeply, is refused rather than built.
    fn charge(&mut self, (weight, depth): (usize, usize), line: Line) -> Result<(), String> {
        self.copied += weight;
        if self.copied > MAX_COPIED || self.depth + depth > 2 * MAX_DEPTH {
            return Err(Self::err(line, "anchors and aliases that copy too much"));
        }
        Ok(())
    }

    /// Lines below `indent` that continue a scalar (blank lines included, as empty text).
    fn continuation(&mut self, indent: usize) -> Vec<&'a str> {
        let mut out = Vec::new();
        while let Some(line) = self.lines.get(self.at) {
            if !line.is_blank() && line.indent <= indent {
                break;
            }
            out.push(line.text);
            self.at += 1;
        }
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        out
    }

    fn inline(&mut self, indent: usize, rest: &str, line: Line) -> Result<Node, String> {
        match rest.chars().next() {
            Some('*') => {
                let name = rest[1..].split(' ').next().unwrap_or("");
                let node = self.anchors.get(name).ok_or_else(|| Self::err(line, "unknown alias"))?;
                let size = shape(node);
                let node = node.clone();
                self.charge(size, line)?;
                Ok(node)
            }
            Some(q @ ('"' | '\'')) => {
                let mut raw = rest[1..].to_string();
                let mut from = 0;
                loop {
                    match close_quote(&raw, q, from) {
                        Ok(end) => {
                            let after = raw[end + 1..].trim_start();
                            if !after.is_empty() && !after.starts_with('#') {
                                return Err(Self::err(line, "text after a closing quote"));
                            }
                            return Ok(Node::Str(unquote(&raw[..end], q)));
                        }
                        Err(resume) => from = resume,
                    }
                    let next = self.lines.get(self.at).ok_or_else(|| Self::err(line, "a quote that never closes"))?;
                    raw.push('\n');
                    raw.push_str(next.text);
                    self.at += 1;
                }
            }
            Some(c @ ('|' | '>')) => {
                let keep = rest.contains('+');
                let lines = self.block_lines(indent);
                let mut text = if c == '|' { lines.join("\n") } else { fold(&lines.join("\n"), '\'') };
                if !lines.is_empty() {
                    text.push('\n');
                }
                if !keep {
                    let strip = rest.contains('-');
                    text = text.trim_end_matches('\n').to_string() + if strip || text.is_empty() { "" } else { "\n" };
                }
                Ok(Node::Str(text))
            }
            Some('[' | '{') => {
                let mut raw = rest.to_string();
                let mut scan = FlowScan::default();
                scan.feed(&raw);
                while !scan.closed() {
                    let next = self.lines.get(self.at).ok_or_else(|| Self::err(line, "a bracket that never closes"))?;
                    let read = raw.len();
                    raw.push(' ');
                    raw.push_str(next.text);
                    scan.feed(&raw[read..]);
                    self.at += 1;
                }
                let mut flow = Flow { text: raw.as_bytes(), src: &raw, at: 0, depth: self.depth };
                flow.node().ok_or_else(|| Self::err(line, "a flow collection that could not be read"))
            }
            _ => {
                let mut parts = vec![without_comment(rest)];
                let more = self.continuation(indent);
                if more.iter().any(|l| key_colon(l).is_some()) {
                    return Err(Self::err(line, "a key inside a value"));
                }
                parts.extend(more.into_iter().map(without_comment));
                Ok(plain(&fold(&parts.join("\n"), '\'')))
            }
        }
    }

    /// A block scalar's lines with the indentation of its first line removed.
    fn block_lines(&mut self, indent: usize) -> Vec<String> {
        let mut lines = Vec::new();
        let mut base = None;
        while let Some(line) = self.lines.get(self.at) {
            if !line.is_blank() && line.indent <= indent {
                break;
            }
            let base = *base.get_or_insert(if line.is_blank() { usize::MAX } else { line.indent });
            let extra = if line.is_blank() || base == usize::MAX { 0 } else { line.indent.saturating_sub(base) };
            lines.push(format!("{}{}", " ".repeat(extra), line.text));
            self.at += 1;
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines
    }
}

/// The brackets and quotes of a flow collection read so far, fed a line at a time so a long one
/// is scanned once.
#[derive(Default)]
struct FlowScan {
    depth: i32,
    quote: Option<char>,
    /// A backslash inside double quotes: the next character is taken as it is.
    escaped: bool,
}

impl FlowScan {
    fn feed(&mut self, text: &str) {
        for c in text.chars() {
            if self.escaped {
                self.escaped = false;
                continue;
            }
            match self.quote {
                Some('"') if c == '\\' => self.escaped = true,
                Some(q) if c == q => self.quote = None,
                Some(_) => {}
                None => match c {
                    '"' | '\'' => self.quote = Some(c),
                    '[' | '{' => self.depth += 1,
                    ']' | '}' => self.depth -= 1,
                    _ => {}
                },
            }
        }
    }

    /// Whether every bracket opened is closed (quotes respected).
    fn closed(&self) -> bool {
        self.depth <= 0 && self.quote.is_none()
    }
}

/// A flow collection (`[a, b]`, `{k: v}`) on one joined line.
struct Flow<'t> {
    text: &'t [u8],
    src: &'t str,
    at: usize,
    depth: usize,
}

impl Flow<'_> {
    fn skip_space(&mut self) {
        while self.text.get(self.at).is_some_and(|b| b.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn node(&mut self) -> Option<Node> {
        self.skip_space();
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let node = match self.text.get(self.at)? {
            b'[' => self.collection(b']', false),
            b'{' => self.collection(b'}', true),
            _ => self.scalar(),
        };
        self.depth -= 1;
        node
    }

    fn collection(&mut self, close: u8, is_map: bool) -> Option<Node> {
        self.at += 1;
        let (mut items, mut entries) = (Vec::new(), Vec::new());
        loop {
            self.skip_space();
            if *self.text.get(self.at)? == close {
                self.at += 1;
                return Some(if is_map { Node::Map(entries) } else { Node::List(items) });
            }
            let first = self.node()?;
            self.skip_space();
            if self.text.get(self.at) == Some(&b':') {
                self.at += 1;
                let value = self.node()?;
                let key = first.as_str().unwrap_or_default().to_string();
                if is_map {
                    entries.push((key, value));
                } else {
                    items.push(Node::Map(vec![(key, value)]));
                }
            } else if is_map {
                entries.push((first.as_str().unwrap_or_default().to_string(), Node::Null));
            } else {
                items.push(first);
            }
            self.skip_space();
            match *self.text.get(self.at)? {
                b',' => self.at += 1,
                b if b == close => {}
                _ => return None,
            }
        }
    }

    fn scalar(&mut self) -> Option<Node> {
        let rest = &self.src[self.at..];
        if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            let (inner, after) = scan_quoted(&rest[1..], q)?;
            self.at = self.src.len() - after.len();
            return Some(Node::Str(unquote(inner, q)));
        }
        let bytes = rest.as_bytes();
        let end = (0..bytes.len()).find(|&i| matches!(bytes[i], b',' | b']' | b'}') || (bytes[i] == b':' && bytes.get(i + 1).is_none_or(|b| b.is_ascii_whitespace()))).unwrap_or(bytes.len());
        self.at += end;
        Some(plain(rest[..end].trim()))
    }
}

/// Reads a YAML document into a tree; an empty document is `Null`.
pub fn parse(text: &str) -> Result<Node, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut p = Parser::new(text);
    let Some(first) = p.peek() else { return Ok(Node::Null) };
    let node = p.block(first.indent)?;
    if let Some(extra) = p.peek() {
        return Err(Parser::err(extra, "unexpected text after the document"));
    }
    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Node {
        Node::Str(text.into())
    }

    #[test]
    fn reads_nested_maps_indentless_lists_and_plain_values() {
        let doc = parse("a: 1\nb:\n  c: two words\n  d: ''\nlist:\n- x\n- y\nempty: {}\nnone: []\nnothing:\nflag: true\n").unwrap();
        assert_eq!(doc.get("a"), Some(&s("1")));
        assert_eq!(doc.get("b").and_then(|b| b.get("c")), Some(&s("two words")));
        assert_eq!(doc.get("b").and_then(|b| b.get("d")), Some(&s("")));
        assert_eq!(doc.get("list"), Some(&Node::List(vec![s("x"), s("y")])));
        assert_eq!((doc.get("empty"), doc.get("none"), doc.get("nothing")), (Some(&Node::Map(vec![])), Some(&Node::List(vec![])), Some(&Node::Null)));
        assert!(doc.get("flag").unwrap().is_true());
    }

    #[test]
    fn reads_what_pyyaml_writes_for_long_and_non_ascii_text() {
        let text = "name: \"Pok\\xE9mon \\u2014 Caf\\xE9\"\nlong: This is a very long plain value that PyYAML folded onto the next line\n  because it passed eighty columns\nquoted: 'It''s here: C:\\Games'\nwrapped: \"first part of a long double quoted line \\\n  that continues\"\n";
        let doc = parse(text).unwrap();
        assert_eq!(doc.get("name"), Some(&s("Pokémon — Café")));
        assert_eq!(doc.get("long"), Some(&s("This is a very long plain value that PyYAML folded onto the next line because it passed eighty columns")));
        assert_eq!(doc.get("quoted"), Some(&s("It's here: C:\\Games")));
        assert_eq!(doc.get("wrapped"), Some(&s("first part of a long double quoted line that continues")));
    }

    #[test]
    fn reads_lists_of_maps_flow_collections_block_scalars_comments_and_aliases() {
        let text = "# made by hand\nitems:\n  - name: A\n    id: 1\n  - name: B # trailing\nflow: {k: v, list: [1, 'two', \"3\"]}\nnote: |\n  line one\n  line two\nbase: &b\n  x: 1\ncopy: *b\n";
        let doc = parse(text).unwrap();
        let items = match doc.get("items") {
            Some(Node::List(items)) => items.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!((items[0].get("id"), items[1].get("name")), (Some(&s("1")), Some(&s("B"))));
        assert_eq!(doc.get("flow").and_then(|f| f.get("list")), Some(&Node::List(vec![s("1"), s("two"), s("3")])));
        assert_eq!(doc.get("note"), Some(&s("line one\nline two\n")));
        assert_eq!(doc.get("copy"), doc.get("base"));
    }

    #[test]
    fn four_space_indents_and_crlf_and_a_bom_are_fine() {
        let doc = parse("\u{feff}Name: Games\r\nExternal_Programs:\r\n    abc:\r\n        name: Hades\r\n").unwrap();
        assert_eq!(doc.get("External_Programs").and_then(|p| p.get("abc")).and_then(|p| p.get("name")), Some(&s("Hades")));
    }

    #[test]
    fn broken_text_is_an_error_not_a_panic() {
        for bad in ["a: \"never closed\n", "a:\n  b: 1\n c: 2\n", "a: [1, 2\n", "a: *nowhere\n", "a: 1\n    b: 2\n", "- a\nb: 1\n"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse("").unwrap(), Node::Null);
        let deep = "a:\n".to_string() + &(1..200).map(|i| format!("{}k:\n", " ".repeat(i))).collect::<String>();
        assert!(parse(&deep).is_err());
        let _ = parse("\"\\U0011ffff\": x\n'a: b");
    }

    #[test]
    fn aliases_that_multiply_and_long_unclosed_text_are_cheap_errors() {
        let mut bomb = String::from("l0: &a0\n- x\n- x\n");
        for i in 1..40 {
            bomb.push_str(&format!("l{i}: &a{i}\n- *a{}\n- *a{}\n", i - 1, i - 1));
        }
        assert!(parse(&bomb).unwrap_err().contains("copy too much"));
        for text in [format!("a: \"{}", "x\n".repeat(40_000)), format!("a: [{}", "x,\n".repeat(40_000))] {
            assert!(parse(&text).is_err());
        }
        let doc = parse("a: \"one \\\n  two\" \nb: [x, \"y\\\n  ]\", 'z''s'\n  , w]\n").unwrap();
        assert_eq!((doc.get("a"), doc.get("b")), (Some(&s("one two")), Some(&Node::List(vec![s("x"), s("y ]"), s("z's"), s("w")]))));
    }

    #[test]
    fn scrambled_yaml_never_panics() {
        const PIECES: [&str; 24] = ["a", ": ", ":", "\n", "  ", "    ", "- ", "-", "\"", "'", "\\", "\\x", "[", "]", "{", "}", ",", "#", "|", ">", "&x ", "*x", "!t ", "é"];
        let mut seed: u64 = 0x5eed;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..(seed % 40) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push_str(PIECES[(seed >> 33) as usize % PIECES.len()]);
            }
            let _ = parse(&text);
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        }
    }
}
