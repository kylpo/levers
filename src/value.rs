//! A lever value: text or a whole number, as written in TOML.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Int(i64),
    Text(String),
}

impl Value {
    /// The value a TOML item holds, if it is text or a whole number.
    pub fn from_toml(item: &toml::Value) -> Option<Value> {
        match item {
            toml::Value::String(s) => Some(Value::Text(s.clone())),
            toml::Value::Integer(i) => Some(Value::Int(*i)),
            _ => None,
        }
    }

    /// Match a value typed on the command line against an enum: text matches
    /// text exactly, and a number-shaped argument also matches a whole number.
    pub fn parse_against(raw: &str, allowed: &[Value]) -> Option<Value> {
        let text = Value::Text(raw.to_string());
        if allowed.contains(&text) {
            return Some(text);
        }
        let int = raw.parse::<i64>().ok().map(Value::Int)?;
        allowed.contains(&int).then_some(int)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i}"),
            Value::Text(s) => f.write_str(s),
        }
    }
}

/// Join values for display: `off, 1, 2`.
pub fn join(values: &[Value], sep: &str) -> String {
    values
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(sep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<Value> {
        vec![
            Value::Text("off".into()),
            Value::Int(1),
            Value::Int(2),
            Value::Text("until_fixed".into()),
        ]
    }

    #[test]
    fn parse_matches_text_and_numbers() {
        assert_eq!(
            Value::parse_against("off", &allowed()),
            Some(Value::Text("off".into()))
        );
        assert_eq!(Value::parse_against("2", &allowed()), Some(Value::Int(2)));
        assert_eq!(Value::parse_against("9", &allowed()), None);
        assert_eq!(Value::parse_against("sometimes", &allowed()), None);
    }

    #[test]
    fn displays_like_python() {
        assert_eq!(join(&allowed(), " | "), "off | 1 | 2 | until_fixed");
    }
}
