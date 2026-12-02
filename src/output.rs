//! Printing values and effective views.

use std::collections::BTreeMap;

use crate::doc::Table;
use crate::schema::Schema;

/// A value as the raw `get <key>` output and messages show it: text bare,
/// numbers as digits.
pub fn plain(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        other => inline(other),
    }
}

/// A value as Python's `repr` shows it in messages: `'text'`, `2`.
pub fn repr(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => repr_str(s),
        other => inline(other),
    }
}

pub fn repr_str(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

/// Python's type name for a value, for "must be a string" messages.
pub fn type_name(v: &toml::Value) -> &'static str {
    match v {
        toml::Value::String(_) => "str",
        toml::Value::Integer(_) => "int",
        toml::Value::Float(_) => "float",
        toml::Value::Boolean(_) => "bool",
        toml::Value::Datetime(_) => "datetime",
        toml::Value::Array(_) => "list",
        toml::Value::Table(_) => "dict",
    }
}

/// A value in TOML inline syntax: `"text"`, `2`, `["a", 1]`.
pub fn inline(v: &toml::Value) -> String {
    toml_value_to_edit(v).to_string().trim().to_string()
}

fn toml_value_to_edit(v: &toml::Value) -> toml_edit::Value {
    match v {
        toml::Value::String(s) => s.as_str().into(),
        toml::Value::Integer(i) => (*i).into(),
        toml::Value::Float(f) => (*f).into(),
        toml::Value::Boolean(b) => (*b).into(),
        toml::Value::Datetime(d) => d
            .to_string()
            .parse()
            .unwrap_or_else(|_| d.to_string().into()),
        toml::Value::Array(a) => {
            toml_edit::Value::Array(a.iter().map(toml_value_to_edit).collect())
        }
        toml::Value::Table(t) => {
            let mut it = toml_edit::InlineTable::new();
            for (k, v) in t {
                it.insert(k, toml_value_to_edit(v));
            }
            toml_edit::Value::InlineTable(it)
        }
    }
}

fn json(v: &toml::Value) -> serde_json::Value {
    match v {
        toml::Value::String(s) => s.clone().into(),
        toml::Value::Integer(i) => (*i).into(),
        toml::Value::Float(f) => (*f).into(),
        toml::Value::Boolean(b) => (*b).into(),
        toml::Value::Datetime(d) => d.to_string().into(),
        toml::Value::Array(a) => a.iter().map(json).collect(),
        toml::Value::Table(t) => {
            // Sorted, like the top level.
            let sorted: BTreeMap<_, _> = t.iter().map(|(k, v)| (k.clone(), json(v))).collect();
            serde_json::Value::Object(sorted.into_iter().collect())
        }
    }
}

/// A view as JSON: two-space indent, keys sorted.
pub fn view_json(data: &Table) -> String {
    let v = json(&toml::Value::Table(data.clone()));
    serde_json::to_string_pretty(&v).expect("JSON serializes")
}

/// A view as TOML: the header as `#` lines, then one `key = value` per lever,
/// in schema order, then any keys the schema doesn't know, in view order.
/// With `order`, keys follow it instead (a `--keys` list).
pub fn view_toml(
    data: &Table,
    header: &[String],
    order: Option<&[String]>,
    schema: &Schema,
) -> String {
    let keys: Vec<&String> = match order {
        Some(o) => o.iter().filter(|k| data.contains_key(*k)).collect(),
        None => schema
            .levers
            .keys()
            .filter(|k| data.contains_key(*k))
            .chain(data.keys().filter(|k| !schema.levers.contains_key(*k)))
            .collect(),
    };
    let mut out: String = header.iter().map(|l| format!("{l}\n")).collect();
    for k in keys {
        let key = toml_edit::Key::new(k.as_str()).display_repr().into_owned();
        out += &format!("{key} = {}\n", inline(&data[k]));
    }
    out
}

/// Split a `--keys` value: comma-separated, blanks dropped.
pub fn parse_csv_keys(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_matches_python() {
        assert_eq!(
            repr(&toml::Value::String("sometimes".into())),
            "'sometimes'"
        );
        assert_eq!(repr(&toml::Value::String("it's".into())), "\"it's\"");
        assert_eq!(repr(&toml::Value::Integer(2)), "2");
    }

    #[test]
    fn json_sorts_keys() {
        let mut t = Table::new();
        t.insert("b".into(), toml::Value::Integer(1));
        t.insert("a".into(), toml::Value::String("x".into()));
        assert_eq!(view_json(&t), "{\n  \"a\": \"x\",\n  \"b\": 1\n}");
    }

    #[test]
    fn csv_keys() {
        assert_eq!(parse_csv_keys(Some(" a, b,,c ")), vec!["a", "b", "c"]);
        assert!(parse_csv_keys(None).is_empty());
    }
}
