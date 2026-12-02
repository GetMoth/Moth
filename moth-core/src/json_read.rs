//! Defensive readers shared by the store parsers (itch.io, Xbox): a field that is missing or
//! the wrong type is `None`, never a panic.

use serde_json::Value;

/// An id that arrives as a JSON whole number or a string: the digits, or the trimmed text.
pub fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => Some(n.as_u64()?.to_string()),
        Value::String(s) => Some(s.trim().to_string()),
        _ => None,
    }
}

/// Trimmed, non-empty text of a string field, cut to `max` characters.
pub fn clean_text(v: Option<&Value>, max: usize) -> Option<String> {
    let text = v?.as_str()?.trim();
    (!text.is_empty()).then(|| text.chars().take(max).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_come_from_whole_numbers_and_trimmed_strings_only() {
        assert_eq!(scalar_text(&json!(42)).as_deref(), Some("42"));
        assert_eq!(scalar_text(&json!(" 7 ")).as_deref(), Some("7"));
        assert_eq!(scalar_text(&json!(-1)), None);
        assert_eq!(scalar_text(&json!(1.5)), None);
        assert_eq!(scalar_text(&json!(null)), None);
    }

    #[test]
    fn text_is_trimmed_cut_and_never_empty() {
        assert_eq!(clean_text(Some(&json!("  abcdef ")), 3).as_deref(), Some("abc"));
        assert_eq!(clean_text(Some(&json!("   ")), 3), None);
        assert_eq!(clean_text(Some(&json!(5)), 3), None);
        assert_eq!(clean_text(None, 3), None);
    }
}
