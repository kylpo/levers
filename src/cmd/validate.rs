//! `levers validate`: check levers files against the schema.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cmd::die;
use crate::discovery::{
    cwd, discover_packages, levers_file_in, resolve, resolve_levers_path, with_yaml_hint,
};
use crate::doc::{self, Table};
use crate::output::{repr, repr_str, type_name};
use crate::resolve::{RESERVED_KEYS, matches};
use crate::schema::{Role, Schema, Scope};
use crate::value::join;

pub fn run(path: Option<&Path>, role: Option<Role>) -> ExitCode {
    let schema = Schema::get();

    // One file: an explicit role, or a path to a file.
    if role.is_some() || path.is_some_and(Path::is_file) {
        let target = match resolve_levers_path(path) {
            Ok(t) => t,
            Err(e) => return die(e, 2),
        };
        return if validate_one(&target, role.unwrap_or(Role::Single), schema) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    // Walk the tree from the root.
    let repo_root = resolve(&path.map(Path::to_path_buf).unwrap_or_else(cwd));
    let root_file = match levers_file_in(&repo_root) {
        Ok(f) => f,
        Err(e) => return die(e, 2),
    };
    if !root_file.is_file() {
        return die(
            with_yaml_hint(format!("{} not found", root_file.display()), &repo_root),
            2,
        );
    }
    let nested = discover_packages(&repo_root);
    let mut targets: Vec<(PathBuf, Role)> = vec![(
        root_file.clone(),
        infer_role_for_root(&root_file, !nested.is_empty(), schema),
    )];
    for d in &nested {
        match levers_file_in(d) {
            Ok(f) => targets.push((f, Role::Package)),
            Err(e) => return die(e, 2),
        }
    }
    let failed = targets
        .iter()
        .filter(|(t, r)| !validate_one(t, *r, schema))
        .count();
    if failed > 0 {
        let plural = if failed == 1 { "" } else { "s" };
        println!("levers validate: {failed} file{plural} failed");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// Infer a file's role from the scopes of the keys it declares: only repo
/// keys → root; only package keys → package; both, neither → single.
pub fn infer_role(data: &Table, schema: &Schema) -> Role {
    let declares = |scope: Scope| {
        schema
            .levers
            .iter()
            .any(|(k, l)| l.scope == scope && data.contains_key(k))
    };
    match (declares(Scope::Repo), declares(Scope::Package)) {
        (true, false) => Role::Root,
        (false, true) => Role::Package,
        _ => Role::Single,
    }
}

/// The root file's role: root when packages exist, else inferred.
fn infer_role_for_root(root_file: &Path, has_nested: bool, schema: &Schema) -> Role {
    if has_nested {
        return Role::Root;
    }
    match doc::load(root_file) {
        Ok(data) => infer_role(&data, schema),
        Err(_) => Role::Single,
    }
}

/// Validate one file, printing the result. True when it is valid.
fn validate_one(target: &Path, role: Role, schema: &Schema) -> bool {
    let shown = target.display();
    if !target.exists() {
        let folder = target.parent().unwrap_or(Path::new("."));
        println!(
            "{}",
            with_yaml_hint(format!("✗ {shown}: not found"), folder)
        );
        return false;
    }
    let data = match doc::load(target) {
        Ok(d) => d,
        Err(e) => {
            println!("✗ {shown}: failed to parse: {e}");
            return false;
        }
    };
    let errors = errors_for(&data, role, schema);
    if errors.is_empty() {
        println!(
            "✓ {shown} valid (role={}, {} keys)",
            role.as_str(),
            data.len()
        );
        return true;
    }
    let plural = if errors.len() == 1 { "" } else { "s" };
    println!(
        "✗ {shown} ({} error{plural}, role={})",
        errors.len(),
        role.as_str()
    );
    for e in errors {
        println!("  - {e}");
    }
    false
}

/// Every problem with `data` as a file of `role`, in a fixed order: unknown
/// keys, forbidden keys, missing keys, bad values (file order), modes.
pub fn errors_for(data: &Table, role: Role, schema: &Schema) -> Vec<String> {
    let mut errors = Vec::new();

    let mut unknown: Vec<&String> = data
        .keys()
        .filter(|k| !schema.levers.contains_key(*k) && !RESERVED_KEYS.contains(&k.as_str()))
        .collect();
    unknown.sort();
    errors.extend(unknown.into_iter().map(|k| format!("unknown key: {k}")));

    for key in schema.forbidden_for(role) {
        if data.contains_key(key) {
            let scope = schema.levers[key].scope.as_str();
            errors.push(format!(
                "{key}: {scope}-scoped, not allowed in role={}",
                role.as_str()
            ));
        }
    }
    for key in schema.required_for(role) {
        if !data.contains_key(key) {
            let scope = schema.levers[key].scope.as_str();
            errors.push(format!("missing required key: {key} (scope={scope})"));
        }
    }
    for (key, value) in data {
        let Some(lever) = schema.lever(key) else {
            continue;
        };
        if !lever.values.iter().any(|v| matches(value, v)) {
            errors.push(format!(
                "{key}: invalid value {} — allowed: {}",
                repr(value),
                join(&lever.values, ", ")
            ));
        }
    }

    if role == Role::Package {
        for k in RESERVED_KEYS {
            if data.contains_key(*k) {
                errors.push(format!(
                    "{k}: root-only, not allowed in role={}",
                    role.as_str()
                ));
            }
        }
    } else {
        errors.extend(modes_errors(data, schema));
    }
    errors
}

/// Problems with the `mode` and `[modes]` keys of a root or single file.
fn modes_errors(data: &Table, schema: &Schema) -> Vec<String> {
    let mut errors = Vec::new();
    let mut modes: Option<&Table> = None;
    match data.get("modes") {
        None => {}
        Some(toml::Value::Table(t)) => modes = Some(t),
        Some(_) => errors.push("modes: must be a mapping of mode-name → definition".into()),
    }

    let allowed_fields = schema.mode_allowed_fields();
    for (name, defn) in modes.into_iter().flatten() {
        let ctx = format!("modes.{name}");
        let Some(defn) = defn.as_table() else {
            errors.push(format!("{ctx}: must be a mapping"));
            continue;
        };
        for req in &schema.mode_schema.required {
            if !defn.contains_key(req) {
                errors.push(format!("{ctx}: missing required field {}", repr_str(req)));
            }
        }
        let mut extras: Vec<&String> = defn
            .keys()
            .filter(|f| !allowed_fields.contains(f.as_str()))
            .collect();
        extras.sort();
        for extra in extras {
            errors.push(format!("{ctx}: unknown field {}", repr_str(extra)));
        }
        let overrides = match defn.get("overrides") {
            None => continue,
            Some(toml::Value::Table(t)) => t,
            Some(_) => {
                errors.push(format!("{ctx}.overrides: must be a mapping"));
                continue;
            }
        };
        for (ok, ov) in overrides {
            let octx = format!("{ctx}.overrides.{ok}");
            if RESERVED_KEYS.contains(&ok.as_str()) {
                errors.push(format!("{octx}: cannot override reserved key"));
            } else if let Some(lever) = schema.lever(ok) {
                if !lever.values.iter().any(|v| matches(ov, v)) {
                    errors.push(format!(
                        "{octx}: invalid value {} — allowed: {}",
                        repr(ov),
                        join(&lever.values, ", ")
                    ));
                }
            } else {
                errors.push(format!("{octx}: unknown lever key"));
            }
        }
    }

    match data.get("mode") {
        None => {}
        Some(toml::Value::String(s)) if s.is_empty() => {}
        Some(toml::Value::String(active)) => {
            if !modes.is_some_and(|m| m.contains_key(active)) {
                let mut defined: Vec<&String> =
                    modes.map(|m| m.keys().collect()).unwrap_or_default();
                defined.sort();
                let hint = if defined.is_empty() {
                    "(no modes defined)".to_string()
                } else {
                    defined
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                errors.push(format!(
                    "mode: {} is not defined in `modes:` — defined: {hint}",
                    repr_str(active)
                ));
            }
        }
        Some(other) => errors.push(format!(
            "mode: must be a string or null (got {})",
            type_name(other)
        )),
    }
    errors
}
