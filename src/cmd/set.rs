//! `levers set`: write lever values, keeping comments and layout.

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use crate::cmd::die;
use crate::discovery::{resolve_levers_path, with_yaml_hint};
use crate::doc::{self, Placement};
use crate::output::{plain, repr_str};
use crate::resolve::to_toml;
use crate::schema::Schema;
use crate::value::{Value, join};

pub fn run(key: Option<&str>, value: Option<&str>, at: Option<&Path>) -> ExitCode {
    let schema = Schema::get();
    let target = match resolve_levers_path(at) {
        Ok(t) => t,
        Err(e) => return die(e, 2),
    };
    if !target.exists() {
        let folder = target.parent().unwrap_or(Path::new("."));
        return die(
            with_yaml_hint(
                format!("{} not found — run `levers init` first", target.display()),
                folder,
            ),
            2,
        );
    }

    let (key, value) = match (key, value) {
        (None, None) => {
            if !std::io::stdin().is_terminal() {
                return die(
                    "`levers set` requires <key> <value> when stdin isn't a tty",
                    2,
                );
            }
            return crate::tui::edit_file(&target, schema);
        }
        (Some(k), Some(v)) => (k, v),
        _ => {
            return die(
                "provide both <key> and <value>, or neither (interactive editor)",
                2,
            );
        }
    };
    let Some(lever) = schema.lever(key) else {
        return die(format_args!("unknown key: {key}"), 2);
    };
    let Some(coerced) = Value::parse_against(value, &lever.values) else {
        return die(
            format_args!(
                "invalid value {} — allowed: {} for {key}",
                repr_str(value),
                join(&lever.values, ", ")
            ),
            2,
        );
    };

    let previous = match doc::load(&target) {
        Ok(data) => data.get(key).cloned(),
        Err(e) => return die(format_args!("failed to parse {}: {e}", target.display()), 2),
    };
    let new = to_toml(&coerced);
    if previous.as_ref() != Some(&new) {
        let mut edit = match doc::load_edit(&target) {
            Ok(d) => d,
            Err(e) => return die(format_args!("failed to parse {}: {e}", target.display()), 2),
        };
        doc::set_top_level(
            &mut edit,
            key,
            doc::edit_value(&coerced),
            Placement::SchemaOrder(schema),
        );
        if let Err(e) = doc::save(&edit, &target) {
            return die(e, 2);
        }
    }

    let shown = target.display();
    match previous {
        None => println!("ok: {shown} {key} = {coerced} (added)"),
        Some(p) if p == new => println!("ok: {shown} {key} = {coerced} (unchanged)"),
        Some(p) => println!("ok: {shown} {key}: {} → {coerced}", plain(&p)),
    }
    ExitCode::SUCCESS
}
