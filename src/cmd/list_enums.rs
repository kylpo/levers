//! `levers list-enums`: allowed values per lever, grouped by category.

use std::process::ExitCode;

use crate::EnumFormat;
use crate::cmd::die;
use crate::schema::{Lever, Role, Schema};
use crate::value::{Value, join};

pub fn run(key: Option<&str>, role: Option<Role>, format: EnumFormat) -> ExitCode {
    let schema = Schema::get();
    let out = match key {
        Some(key) => match schema.lever(key) {
            Some(lever) => one(key, lever, format),
            None => return die(format_args!("unknown key: {key}"), 2),
        },
        None => all(schema, role, format),
    };
    print!("{out}");
    ExitCode::SUCCESS
}

fn one(key: &str, lever: &Lever, format: EnumFormat) -> String {
    match format {
        EnumFormat::Text => {
            let mut s = format!(
                "{key} ({}): {}\n",
                lever.scope.as_str(),
                join(&lever.values, " | ")
            );
            if let Some(dep) = &lever.depends_on {
                s += &format!(
                    "  (enabled when {} in [{}])\n",
                    dep.key,
                    join(&dep.enabled_when, " | ")
                );
            }
            s
        }
        EnumFormat::Toml => format!("{key} = {}\n", toml_array(&lever.values)),
        EnumFormat::Json => {
            let map = serde_json::json!({ key: lever.values });
            format!(
                "{}\n",
                serde_json::to_string_pretty(&map).expect("values serialize")
            )
        }
    }
}

fn all(schema: &Schema, role: Option<Role>, format: EnumFormat) -> String {
    let included = |lever: &Lever| role.is_none_or(|r| r.allowed_scopes().contains(&lever.scope));
    let mut out = String::new();
    let mut json = serde_json::Map::new();
    for (cat_id, cat) in &schema.categories {
        let levers: Vec<(&String, &Lever)> = schema
            .levers
            .iter()
            .filter(|(_, l)| &l.category == cat_id && included(l))
            .collect();
        if levers.is_empty() {
            continue;
        }
        match format {
            EnumFormat::Text => {
                out += &format!("# {}\n", cat.label);
                for (key, lever) in levers {
                    out += &format!(
                        "  {key} ({}): {}\n",
                        lever.scope.as_str(),
                        join(&lever.values, " | ")
                    );
                    if let Some(dep) = &lever.depends_on {
                        out += &format!(
                            "    (enabled when {} in [{}])\n",
                            dep.key,
                            join(&dep.enabled_when, " | ")
                        );
                    }
                }
                out += "\n";
            }
            EnumFormat::Toml => {
                out += &format!("# {}\n", cat.label);
                for (key, lever) in levers {
                    out += &format!("{key} = {}\n", toml_array(&lever.values));
                }
            }
            EnumFormat::Json => {
                for (key, lever) in levers {
                    json.insert(
                        key.clone(),
                        serde_json::to_value(&lever.values).expect("values serialize"),
                    );
                }
            }
        }
    }
    if let EnumFormat::Json = format {
        out = format!(
            "{}\n",
            serde_json::to_string_pretty(&json).expect("values serialize")
        );
    }
    out
}

fn toml_array(values: &[Value]) -> String {
    let items: Vec<String> = values
        .iter()
        .map(|v| match v {
            Value::Int(i) => i.to_string(),
            Value::Text(s) => toml_edit::Value::from(s.as_str())
                .to_string()
                .trim()
                .to_string(),
        })
        .collect();
    format!("[{}]", items.join(", "))
}
