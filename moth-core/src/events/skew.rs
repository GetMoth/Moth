use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// What a set's value means for one synced table, read with the columns this version knows.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    /// The values of the known columns in order, and the fields of columns only a newer version has.
    Row { values: Vec<Value>, extras: Map<String, Value> },
    /// This version cannot store the value; the text says why.
    Unapplied(String),
}

fn from_object(columns: &[&str], object: &Map<String, Value>) -> Decoded {
    if let Some(missing) = columns.iter().find(|c| !object.contains_key(**c)) {
        return Decoded::Unapplied(format!("the value has no {missing}"));
    }
    let values = columns.iter().map(|c| object[*c].clone()).collect();
    let extras = object.iter().filter(|(k, _)| !columns.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    Decoded::Row { values, extras }
}

/// Reads a set's value for a table whose value columns are `columns`. One column is a plain value;
/// several are an array in column order (the first format) or an object keyed by column name. An array
/// of another width, or an object missing a known column, came from a version with a different table.
pub fn decode(columns: &[&str], value: &Value) -> Decoded {
    match (columns.len(), value) {
        (0, _) => Decoded::Row { values: Vec::new(), extras: Map::new() },
        (1, Value::Object(object)) => from_object(columns, object),
        (1, Value::Array(_)) => Decoded::Unapplied("the value is a list where this version has one column".to_string()),
        (1, v) => Decoded::Row { values: vec![v.clone()], extras: Map::new() },
        (n, Value::Array(items)) if items.len() == n => Decoded::Row { values: items.clone(), extras: Map::new() },
        (n, Value::Array(items)) => Decoded::Unapplied(format!("the value has {} columns where this version has {n}", items.len())),
        (_, Value::Object(object)) => from_object(columns, object),
        (n, _) => Decoded::Unapplied(format!("the value is not {n} columns")),
    }
}

/// The value to record for a row: a plain value for one column, otherwise an object keyed by column
/// name (with the fields of columns this version does not know) when `keyed`, else an array in column order.
pub fn encode(columns: &[&str], values: &[Value], extras: &Map<String, Value>, keyed: bool) -> Value {
    match (columns.len(), keyed) {
        (0, _) => Value::Null,
        (1, _) => values.first().cloned().unwrap_or(Value::Null),
        (_, false) => Value::Array(values.to_vec()),
        (_, true) => {
            let mut object = extras.clone();
            for (column, value) in columns.iter().zip(values) {
                object.insert((*column).to_string(), value.clone());
            }
            Value::Object(object)
        }
    }
}

/// A key this version could not apply, with the value that was refused and what the table held for it then.
#[derive(Debug, Clone, PartialEq)]
pub struct Unapplied {
    pub key: String,
    pub value: Value,
    pub local: Option<Value>,
}

/// Makes `recorded` agree with the table for every unapplied key whose refused value is still the
/// newest one, so nothing is sent back about it: not a set that undoes the other device's, not a
/// removal. A key the person changed here since (the table no longer holds what it held then) is left
/// alone, so that edit is recorded and wins.
pub fn hold_back(recorded: &mut BTreeMap<String, Value>, held: &[Unapplied], current: &BTreeMap<String, Value>) {
    for entry in held {
        if recorded.get(&entry.key) != Some(&entry.value) || current.get(&entry.key) != entry.local.as_ref() {
            continue;
        }
        match &entry.local {
            Some(local) => recorded.insert(entry.key.clone(), local.clone()),
            None => recorded.remove(&entry.key),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const COLS: [&str; 3] = ["a", "b", "c"];

    #[test]
    fn an_array_of_the_known_width_and_an_object_with_every_column_both_read() {
        assert_eq!(decode(&COLS, &json!([1, 2, 3])), Decoded::Row { values: vec![json!(1), json!(2), json!(3)], extras: Map::new() });
        let Decoded::Row { values, extras } = decode(&COLS, &json!({"c": 3, "a": 1, "b": 2, "d": 4})) else { panic!("applies") };
        assert_eq!(values, [json!(1), json!(2), json!(3)]);
        assert_eq!(extras["d"], json!(4));
    }

    #[test]
    fn another_width_or_a_missing_column_is_unapplied_not_guessed() {
        assert!(matches!(decode(&COLS, &json!([1, 2, 3, 4])), Decoded::Unapplied(_)));
        assert!(matches!(decode(&COLS, &json!([1, 2])), Decoded::Unapplied(_)));
        assert!(matches!(decode(&COLS, &json!({"a": 1, "b": 2})), Decoded::Unapplied(_)));
        assert!(matches!(decode(&COLS, &json!("x")), Decoded::Unapplied(_)));
        assert!(matches!(decode(&["a"], &json!([1, 2])), Decoded::Unapplied(_)));
    }

    #[test]
    fn one_column_is_a_plain_value_and_may_also_arrive_keyed() {
        assert_eq!(decode(&["a"], &json!("x")), Decoded::Row { values: vec![json!("x")], extras: Map::new() });
        assert_eq!(decode(&["a"], &json!({"a": "x", "z": 1})), Decoded::Row { values: vec![json!("x")], extras: [("z".to_string(), json!(1))].into_iter().collect() });
        assert_eq!(encode(&["a"], &[json!("x")], &Map::new(), true), json!("x"));
        assert!(matches!(decode(&[], &json!(1)), Decoded::Row { .. }));
    }

    #[test]
    fn encoding_keeps_the_extras_a_newer_version_sent_and_never_lets_them_shadow_a_known_column() {
        let extras: Map<String, Value> = [("d".to_string(), json!(4)), ("a".to_string(), json!("stale"))].into_iter().collect();
        let keyed = encode(&COLS, &[json!(1), json!(2), json!(3)], &extras, true);
        assert_eq!(keyed, json!({"a": 1, "b": 2, "c": 3, "d": 4}));
        assert_eq!(encode(&COLS, &[json!(1), json!(2), json!(3)], &extras, false), json!([1, 2, 3]));
        assert_eq!(decode(&COLS, &keyed), Decoded::Row { values: vec![json!(1), json!(2), json!(3)], extras: [("d".to_string(), json!(4))].into_iter().collect() });
    }

    fn map(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn held(key: &str, value: Value, local: Option<Value>) -> Unapplied {
        Unapplied { key: key.to_string(), value, local }
    }

    #[test]
    fn a_refused_value_is_held_back_while_the_table_is_as_it_was() {
        let mut recorded = map(&[("k", json!([9, 9])), ("other", json!(1))]);
        hold_back(&mut recorded, &[held("k", json!([9, 9]), Some(json!([1, 1])))], &map(&[("k", json!([1, 1]))]));
        assert_eq!(recorded["k"], json!([1, 1]));
        assert_eq!(recorded["other"], json!(1));
    }

    #[test]
    fn a_refused_value_for_a_row_the_table_lacks_is_not_a_removal() {
        let mut recorded = map(&[("k", json!("new"))]);
        hold_back(&mut recorded, &[held("k", json!("new"), None)], &BTreeMap::new());
        assert!(recorded.is_empty());
    }

    #[test]
    fn an_edit_made_here_since_is_not_held_back() {
        let mut recorded = map(&[("k", json!([9, 9]))]);
        hold_back(&mut recorded, &[held("k", json!([9, 9]), Some(json!([1, 1])))], &map(&[("k", json!([2, 2]))]));
        assert_eq!(recorded["k"], json!([9, 9]));
    }

    #[test]
    fn a_refused_value_that_is_no_longer_the_newest_is_ignored() {
        let mut recorded = map(&[("k", json!([5, 5]))]);
        hold_back(&mut recorded, &[held("k", json!([9, 9]), Some(json!([1, 1])))], &map(&[("k", json!([1, 1]))]));
        assert_eq!(recorded["k"], json!([5, 5]));
    }
}
