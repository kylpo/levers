//! The effective view at a path: root file + nearest package file, merged,
//! then the stage profile, the mode overlay and gated-off defaults.

use std::path::{Path, PathBuf};

use crate::discovery::{
    find_package_levers, find_repo_root, levers_file_in, resolve, with_yaml_hint,
};
use crate::doc::{self, Table};
use crate::schema::Schema;
use crate::value::Value;

/// Keys in a levers file that aren't levers.
pub const RESERVED_KEYS: &[&str] = &["mode", "modes"];

pub struct Resolved {
    /// The effective view, reserved keys removed.
    pub data: Table,
    pub root_file: PathBuf,
    pub pkg_file: Option<PathBuf>,
    /// The mode whose overlay applied, if any.
    pub active_mode: Option<String>,
    /// {lever: overlay value} the mode actually applied.
    pub mode_overrides: Table,
    /// The merged view before the stage profile and mode overlay.
    pub pre_overlay: Table,
}

pub fn to_toml(v: &Value) -> toml::Value {
    match v {
        Value::Int(i) => toml::Value::Integer(*i),
        Value::Text(s) => toml::Value::String(s.clone()),
    }
}

/// Whether a file's value equals a schema value.
pub fn matches(v: &toml::Value, schema_value: &Value) -> bool {
    Value::from_toml(v).as_ref() == Some(schema_value)
}

pub fn strip_reserved(data: &Table) -> Table {
    data.iter()
        .filter(|(k, _)| !RESERVED_KEYS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Fill each stage-supplied lever that `data` doesn't declare from its
/// lifecycle_stage default. Explicit values always win.
pub fn apply_stage_profile(data: &Table, schema: &Schema) -> Table {
    let mut out = data.clone();
    let stage = data.get("lifecycle_stage").and_then(toml::Value::as_str);
    if let Some(profile) = stage.and_then(|s| schema.stage_profiles.get(s)) {
        for (key, value) in profile {
            if !out.contains_key(key) {
                out.insert(key.clone(), to_toml(value));
            }
        }
    }
    out
}

/// Apply the active mode's overrides. `root_data` is the unmodified root
/// file, which holds `mode` and `[modes]`. Returns (view, active mode, applied).
pub fn apply_mode_overlay(data: &Table, root_data: &Table) -> (Table, Option<String>, Table) {
    let modes = doc::modes(root_data);
    let Some(active) = doc::active_mode(root_data).filter(|m| modes.contains_key(*m)) else {
        return (data.clone(), None, Table::new());
    };
    let overrides = modes[active]
        .as_table()
        .and_then(|m| m.get("overrides"))
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default();
    let mut out = data.clone();
    let mut applied = Table::new();
    for (k, v) in overrides {
        if RESERVED_KEYS.contains(&k.as_str()) {
            continue;
        }
        out.insert(k.clone(), v.clone());
        applied.insert(k, v);
    }
    (out, Some(active.to_string()), applied)
}

/// Report a lever whose `depends_on` isn't satisfied as its `disabled_default`.
pub fn apply_disabled_defaults(data: &Table, schema: &Schema) -> Table {
    let mut out = data.clone();
    for key in data.keys() {
        let Some(dep) = schema.lever(key).and_then(|l| l.depends_on.as_ref()) else {
            continue;
        };
        let enabled = data
            .get(&dep.key)
            .is_some_and(|v| dep.enabled_when.iter().any(|w| matches(v, w)));
        if !enabled {
            out.insert(key.clone(), to_toml(&dep.disabled_default));
        }
    }
    out
}

/// The effective view at `target`. `Err` carries the message to print.
pub fn resolve_one(
    target: &Path,
    repo_root_override: Option<&Path>,
    schema: &Schema,
    no_mode: bool,
) -> Result<Resolved, String> {
    let abs_target = resolve(target);
    let repo_root = match repo_root_override {
        Some(r) => resolve(r),
        None => find_repo_root(&abs_target).ok_or_else(|| {
            format!(
                "could not find repo root for {} (no .git found). Pass --repo-root to override.",
                target.display()
            )
        })?,
    };

    let root_file = levers_file_in(&repo_root)?;
    if !root_file.is_file() {
        return Err(with_yaml_hint(
            format!(
                "no .levers.toml or .config/levers.toml at repo root ({}) — run `levers init` to author one",
                repo_root.display()
            ),
            &repo_root,
        ));
    }
    if !abs_target.starts_with(&repo_root) {
        return Err(format!(
            "{} is outside repo root {}",
            target.display(),
            repo_root.display()
        ));
    }

    let root_data = load_or_err(&root_file)?;
    let mut merged = root_data.clone();
    let mut pkg_file = find_package_levers(&abs_target, &repo_root)?;
    match &pkg_file {
        Some(p) if *p != root_file => {
            for (k, v) in load_or_err(p)? {
                merged.insert(k, v);
            }
        }
        _ => pkg_file = None,
    }

    let pre_overlay = strip_reserved(&merged);
    let staged = apply_stage_profile(&pre_overlay, schema);
    let (post, active_mode, mode_overrides) = if no_mode {
        (staged, None, Table::new())
    } else {
        apply_mode_overlay(&staged, &root_data)
    };
    Ok(Resolved {
        data: apply_disabled_defaults(&post, schema),
        root_file,
        pkg_file,
        active_mode,
        mode_overrides,
        pre_overlay,
    })
}

fn load_or_err(path: &Path) -> Result<Table, String> {
    doc::load(path).map_err(|e| format!("failed to parse {}: {e}", path.display()))
}
