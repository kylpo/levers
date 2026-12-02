//! `levers get` and `levers merge-strictest`: effective views.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::ViewFormat;
use crate::cmd::die;
use crate::discovery::cwd;
use crate::doc::Table;
use crate::output::{parse_csv_keys, plain, repr_str, view_json, view_toml};
use crate::resolve::{Resolved, matches, resolve_one};
use crate::schema::Schema;

pub struct GetArgs<'a> {
    pub key: Option<&'a str>,
    pub at: Option<&'a Path>,
    pub keys: Option<&'a str>,
    pub format: ViewFormat,
    pub repo_root: Option<&'a Path>,
    pub no_mode: bool,
}

pub fn get(a: GetArgs) -> ExitCode {
    let schema = Schema::get();
    if a.key.is_some() && a.keys.is_some() {
        return die("--keys cannot be combined with a positional key", 2);
    }
    if let Some(key) = a.key.filter(|k| schema.lever(k).is_none()) {
        return die(format_args!("unknown lever key: {key}"), 2);
    }
    let key_filter = parse_csv_keys(a.keys);
    if let Some(k) = key_filter.iter().find(|k| schema.lever(k).is_none()) {
        return die(format_args!("unknown lever key: {k}"), 2);
    }

    let target: PathBuf = a.at.map(Path::to_path_buf).unwrap_or_else(cwd);
    let r = match resolve_one(&target, a.repo_root, schema, a.no_mode) {
        Ok(r) => r,
        Err(e) => return die(e, 1),
    };

    if let Some(key) = a.key {
        let Some(value) = r.data.get(key) else {
            return die(
                format_args!(
                    "{key} is not declared in the effective view for {}",
                    target.display()
                ),
                1,
            );
        };
        println!("{}", plain(value));
        if r.mode_overrides.contains_key(key) {
            let declared = r.pre_overlay.get(key);
            if declared != Some(value) {
                let declared = declared.map_or("(unset)".to_string(), plain);
                eprintln!(
                    "note: {key}={} from mode {} (declared: {declared})",
                    plain(value),
                    repr_str(r.active_mode.as_deref().unwrap_or_default())
                );
            }
        }
        return ExitCode::SUCCESS;
    }

    let out = narrow(&r.data, &key_filter);
    let header = [
        format!("# Synthesized by `levers get` for {}", target.display()),
        format!("# Root: {}", r.root_file.display()),
        match &r.pkg_file {
            Some(p) => format!("# Package: {}", p.display()),
            None => "# Package: (none — single-repo or no nearest-ancestor package file)".into(),
        },
        mode_line(&r, a.no_mode),
        format!("# Keys: {}", keys_label(&key_filter)),
    ];
    emit(&out, a.format, &header, &key_filter, schema);
    ExitCode::SUCCESS
}

fn mode_line(r: &Resolved, no_mode: bool) -> String {
    match (&r.active_mode, no_mode) {
        (_, true) => "# Mode: (bypassed via --no-mode)".into(),
        (None, false) => "# Mode: (none)".into(),
        (Some(active), false) => {
            let n = r.mode_overrides.len();
            let plural = if n == 1 { "" } else { "s" };
            format!("# Mode: {active} (overrides {n} key{plural})")
        }
    }
}

fn keys_label(filter: &[String]) -> String {
    if filter.is_empty() {
        "(all)".into()
    } else {
        filter.join(",")
    }
}

/// `data` narrowed to `keys` (in `keys` order), or all of it when empty.
fn narrow(data: &Table, keys: &[String]) -> Table {
    if keys.is_empty() {
        return data.clone();
    }
    keys.iter()
        .filter_map(|k| data.get(k).map(|v| (k.clone(), v.clone())))
        .collect()
}

fn emit(data: &Table, format: ViewFormat, header: &[String], order: &[String], schema: &Schema) {
    match format {
        ViewFormat::Json => println!("{}", view_json(data)),
        ViewFormat::Toml => {
            let order = (!order.is_empty()).then_some(order);
            print!("{}", view_toml(data, header, order, schema));
        }
    }
}

pub fn merge_strictest(
    paths: &[PathBuf],
    keys: Option<&str>,
    format: ViewFormat,
    repo_root: Option<&Path>,
) -> ExitCode {
    let schema = Schema::get();
    let key_filter = parse_csv_keys(keys);
    if let Some(k) = key_filter.iter().find(|k| schema.lever(k).is_none()) {
        return die(format_args!("unknown lever key: {k}"), 2);
    }
    let mut resolved = Vec::new();
    for p in paths {
        match resolve_one(p, repo_root, schema, false) {
            Ok(r) => resolved.push(r),
            Err(e) => return die(e, 1),
        }
    }

    let target_keys: Vec<String> = if key_filter.is_empty() {
        schema.levers.keys().cloned().collect()
    } else {
        key_filter.clone()
    };
    let mut merged = Table::new();
    for k in &target_keys {
        let vals: Vec<&toml::Value> = resolved.iter().filter_map(|r| r.data.get(k)).collect();
        let Some(first) = vals.first() else { continue };
        if vals.iter().all(|v| v == first) {
            merged.insert(k.clone(), (*first).clone());
            continue;
        }
        let Some(order) = &schema.levers[k].strictness else {
            return die(
                format_args!(
                    "lever {} is not strictness-mergeable across packages — split the change or pick per-package",
                    repr_str(k)
                ),
                1,
            );
        };
        let winner = order
            .iter()
            .find_map(|s| vals.iter().find(|v| matches(v, s)));
        match winner {
            Some(w) => {
                merged.insert(k.clone(), (*w).clone());
            }
            None => return die(format_args!("unexpected: no winner for {k}"), 2),
        }
    }

    let header = [
        format!(
            "# Synthesized by `levers merge-strictest` across {} path(s)",
            paths.len()
        ),
        format!("# Root: {}", resolved[0].root_file.display()),
        format!("# Keys: {}", keys_label(&key_filter)),
    ];
    emit(&merged, format, &header, &key_filter, schema);
    ExitCode::SUCCESS
}
