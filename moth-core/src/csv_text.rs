//! CSV text in and out, with no files. Reading accepts comma, semicolon and tab files (the
//! delimiter is guessed from the header line), a byte-order mark, quoted fields with `""`,
//! embedded newlines and CRLF. Writing always uses commas and guards against spreadsheet
//! formula injection.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvError {
    UnterminatedQuote { line: usize },
}

impl std::fmt::Display for CsvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CsvError::UnterminatedQuote { line } => write!(f, "A quoted value starting on line {line} never closes."),
        }
    }
}

impl CsvError {
    /// The error in `lang`.
    pub fn message(&self, lang: crate::i18n::Lang) -> String {
        match self {
            CsvError::UnterminatedQuote { line } => crate::i18n::tr_with(lang, "A quoted value starting on line {} never closes.", &[&line.to_string()]),
        }
    }
}

const DELIMITERS: [char; 3] = [',', ';', '\t'];

/// The delimiter used most outside quotes in the first line; a comma when none appears.
pub fn sniff_delimiter(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let mut counts = [0usize; 3];
    let mut quoted = false;
    for c in first.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted {
            if let Some(i) = DELIMITERS.iter().position(|d| *d == c) {
                counts[i] += 1;
            }
        }
    }
    let best = (0..3).max_by_key(|i| (counts[*i], std::cmp::Reverse(*i))).unwrap_or(0);
    if counts[best] == 0 { ',' } else { DELIMITERS[best] }
}

struct Reader {
    rows: Vec<Vec<String>>,
    lines: Vec<usize>,
    row_start: usize,
    row: Vec<String>,
    field: String,
    line: usize,
    quote_line: Option<usize>,
}

impl Reader {
    fn new() -> Self {
        Reader { rows: vec![], lines: vec![], row_start: 1, row: vec![], field: String::new(), line: 1, quote_line: None }
    }

    fn end_field(&mut self) {
        self.row.push(std::mem::take(&mut self.field));
    }

    fn end_row(&mut self) {
        self.end_field();
        let row = std::mem::take(&mut self.row);
        if row.iter().any(|f| !f.trim().is_empty()) {
            self.rows.push(row);
            self.lines.push(self.row_start);
        }
    }

    fn end_line(&mut self) {
        self.end_row();
        self.line += 1;
        self.row_start = self.line;
    }

    fn quoted_char(&mut self, c: char, next: Option<char>) -> bool {
        match c {
            '"' if next == Some('"') => {
                self.field.push('"');
                return true;
            }
            '"' => self.quote_line = None,
            '\n' => {
                self.line += 1;
                self.field.push(c);
            }
            _ => self.field.push(c),
        }
        false
    }

    fn plain_char(&mut self, c: char, next: Option<char>, delimiter: char) -> bool {
        match c {
            '"' if self.field.is_empty() => self.quote_line = Some(self.line),
            c if c == delimiter => self.end_field(),
            '\r' => {
                self.end_line();
                return next == Some('\n');
            }
            '\n' => self.end_line(),
            _ => self.field.push(c),
        }
        false
    }

    fn finish(mut self) -> Result<(Vec<Vec<String>>, Vec<usize>), CsvError> {
        if let Some(line) = self.quote_line {
            return Err(CsvError::UnterminatedQuote { line });
        }
        if !self.field.is_empty() || !self.row.is_empty() {
            self.end_row();
        }
        Ok((self.rows, self.lines))
    }
}

/// Rows of fields. Blank lines are dropped.
pub fn parse(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    parse_numbered(text).map(|t| t.rows)
}

/// The rows of a file with the line each started on and the delimiter that was read.
pub struct Table {
    pub rows: Vec<Vec<String>>,
    /// The 1-based file line each row starts on; blank lines and multi-line cells make this differ from the row's index.
    pub lines: Vec<usize>,
    pub delimiter: char,
}

pub fn parse_numbered(text: &str) -> Result<Table, CsvError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delimiter = sniff_delimiter(text);
    let mut r = Reader::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let skip_next = if r.quote_line.is_some() { r.quoted_char(c, next) } else { r.plain_char(c, next, delimiter) };
        if skip_next {
            chars.next();
        }
    }
    let (rows, lines) = r.finish()?;
    Ok(Table { rows, lines, delimiter })
}

/// A cell read back from a file Moth (or a spreadsheet) wrote: the `'` that `text_field` puts in
/// front of a formula-looking value is taken off again.
pub fn unguard(cell: &str) -> &str {
    match cell.strip_prefix('\'') {
        Some(rest) if rest.trim_start().starts_with(['=', '+', '-', '@', '\t', '\r']) => rest,
        _ => cell,
    }
}

/// One text cell for writing. A value a spreadsheet would run as a formula (`=`, `+`, `-`, `@`,
/// tab or carriage return first, even after leading whitespace) gets a leading `'`; commas, quotes and newlines are quoted.
pub fn text_field(value: &str) -> String {
    let guarded = if value.trim_start().starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{value}") } else { value.to_string() };
    quote_if_needed(&guarded)
}

/// A number or other value Moth itself produced: quoted if needed, never formula-guarded.
pub fn plain_field(value: &str) -> String {
    quote_if_needed(value)
}

fn quote_if_needed(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_string() }
}

/// A finished line: already-escaped fields joined with commas, ended by `\n`.
pub fn line(fields: &[String]) -> String {
    let mut out = fields.join(",");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        parse(text).unwrap()
    }

    #[test]
    fn plain_comma_file() {
        assert_eq!(rows("Name,Hours\nCeleste,12\nHades,30.5\n"), vec![vec!["Name", "Hours"], vec!["Celeste", "12"], vec!["Hades", "30.5"]]);
    }

    #[test]
    fn quotes_commas_escaped_quotes_and_newlines_inside_fields() {
        let got = rows("Name,Note\n\"Hades, II\",\"said \"\"wow\"\"\nthen left\"\n");
        assert_eq!(got[1], vec!["Hades, II", "said \"wow\"\nthen left"]);
    }

    #[test]
    fn byte_order_mark_and_crlf() {
        assert_eq!(rows("\u{feff}Title,Hours\r\nCeleste,3\r\n"), vec![vec!["Title", "Hours"], vec!["Celeste", "3"]]);
    }

    #[test]
    fn semicolon_and_tab_dialects_are_guessed_from_the_header() {
        assert_eq!(rows("Name;Hours\nCeleste;3,5\n")[1], vec!["Celeste", "3,5"]);
        assert_eq!(rows("Name\tHours\nCeleste\t3\n")[1], vec!["Celeste", "3"]);
        assert_eq!(sniff_delimiter("\"a;b\",c"), ',');
    }

    #[test]
    fn blank_lines_are_dropped_and_a_last_line_without_newline_is_kept() {
        assert_eq!(rows("a,b\n\n,\nc,d"), vec![vec!["a", "b"], vec!["c", "d"]]);
    }

    #[test]
    fn rows_know_their_real_file_line() {
        let t = parse_numbered("a,b\n\n\"x\ny\",1\nz,2").unwrap();
        assert_eq!(t.lines, vec![1, 3, 5]);
        assert_eq!(t.delimiter, ',');
        assert_eq!(parse_numbered("a;b\n1;2\r\n\r\n3;4\r\n").unwrap().lines, vec![1, 2, 4]);
    }

    #[test]
    fn the_formula_guard_is_taken_off_on_the_way_back_in() {
        for v in ["=1+1", "-Odd", "+1", "@sum", " =x"] {
            assert_eq!(unguard(&text_field(v)), v, "{v}");
        }
        assert_eq!(unguard("'Tis the season"), "'Tis the season", "an ordinary leading apostrophe stays");
        assert_eq!(unguard("Hades"), "Hades");
    }

    #[test]
    fn an_unclosed_quote_is_an_error_with_its_line() {
        assert_eq!(parse("a,b\n\"oops,1\n").unwrap_err(), CsvError::UnterminatedQuote { line: 2 });
    }

    #[test]
    fn formula_injection_is_guarded_and_quoting_round_trips() {
        assert_eq!(text_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(text_field("+1"), "'+1");
        assert_eq!(text_field("-2"), "'-2");
        assert_eq!(text_field("@sum"), "'@sum");
        assert_eq!(text_field(" =1+1"), "' =1+1");
        assert_eq!(text_field("\u{a0}@x"), "'\u{a0}@x");
        assert_eq!(text_field("  Hades"), "  Hades");
        assert_eq!(text_field("Hades"), "Hades");
        assert_eq!(plain_field("-1.5"), "-1.5");
        let tricky = "A, \"B\"\nC";
        let written = line(&[text_field(tricky), plain_field("1")]);
        assert_eq!(rows(&format!("x,y\n{written}"))[1], vec![tricky.to_string(), "1".to_string()]);
    }
}
