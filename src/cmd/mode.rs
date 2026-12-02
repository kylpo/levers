//! `levers mode`: show, list, set and clear the active mode overlay.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cmd::die;
use crate::discovery::{cwd, find_repo_root, levers_file_in, resolve, with_yaml_hint};
use crate::doc::{self, Table};
use crate::output::plain;

/// The repo root's levers file. `Err` is the exit code, already reported.
pub fn root_levers_file(repo_root: Option<&Path>) -> Result<PathBuf, ExitCode> {
    let root = match repo_root {
        Some(r) => resolve(r),
        None => find_repo_root(&resolve(&cwd())).ok_or_else(|| {
            die(
                "not inside a git repository — pass --repo-root to locate .levers.toml",
                1,
            )
        })?,
    };
    let target = levers_file_in(&root).map_err(|e| die(e, 2))?;
    if !target.is_file() {
        return Err(die(
            with_yaml_hint(
                format!("{} not found — run `levers init` first", target.display()),
                &root,
            ),
            1,
        ));
    }
    Ok(target)
}

fn load(target: &Path) -> Result<Table, ExitCode> {
    doc::load(target).map_err(|e| die(format_args!("failed to parse {}: {e}", target.display()), 2))
}

/// Bare `levers mode`: the active mode and what it overrides.
pub fn show(repo_root: Option<&Path>) -> ExitCode {
    let data = match root_levers_file(repo_root).and_then(|t| load(&t)) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let modes = doc::modes(&data);
    let Some(active) = doc::active_mode(&data) else {
        println!("active: (none)");
        if !modes.is_empty() {
            let names: Vec<&str> = modes.keys().map(String::as_str).collect();
            println!("available: {}", names.join(", "));
        }
        return ExitCode::SUCCESS;
    };
    let Some(defn) = modes.get(active) else {
        println!("active: {active}  ⚠ not defined in `modes:`");
        return ExitCode::SUCCESS;
    };
    let overrides = defn
        .as_table()
        .and_then(|d| d.get("overrides"))
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default();
    println!("active: {active}");
    println!("overrides ({}):", overrides.len());
    for (k, v) in &overrides {
        let declared = data.get(k).map_or("(unset)".to_string(), plain);
        println!("  {k}: {declared} → {}", plain(v));
    }
    ExitCode::SUCCESS
}

/// `levers mode list`: every defined mode, the active one starred.
pub fn list(repo_root: Option<&Path>) -> ExitCode {
    let data = match root_levers_file(repo_root).and_then(|t| load(&t)) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let modes = doc::modes(&data);
    if modes.is_empty() {
        println!("(no modes defined in this project)");
        println!(
            "a fresh `levers init --no-interactive --at <dir>` file ends with a default [modes.*] block to copy in"
        );
        return ExitCode::SUCCESS;
    }
    let active = doc::active_mode(&data);
    for (name, defn) in &modes {
        let marker = if Some(name.as_str()) == active {
            "*"
        } else {
            " "
        };
        let field = |f: &str| {
            defn.as_table()
                .and_then(|d| d.get(f))
                .and_then(toml::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from)
        };
        let suffix = field("description")
            .or_else(|| field("label"))
            .map_or(String::new(), |d| format!(" — {d}"));
        println!("  {marker} {name}{suffix}");
    }
    ExitCode::SUCCESS
}
