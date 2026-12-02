//! `levers init`: create a levers file from a built-in template.

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cmd::die;
use crate::discovery::{LEVERS_FILE, cwd, find_repo_root, levers_file_in, owning_folder, resolve};
use crate::schema::{Role, Schema};

pub fn template(role: Role) -> &'static str {
    match role {
        Role::Single => include_str!("../../templates/single.toml"),
        Role::Root => include_str!("../../templates/root.toml"),
        Role::Package => include_str!("../../templates/package.toml"),
    }
}

pub fn run(role: Role, at: Option<&Path>, force: bool, no_interactive: bool) -> ExitCode {
    let at_path: PathBuf = at.map(Path::to_path_buf).unwrap_or_else(cwd);
    // `--at some/levers.toml` names the file; otherwise `--at` is its folder.
    let explicit_file = (at_path.extension().is_some_and(|e| e == "toml") && !at_path.is_dir())
        .then(|| at_path.clone());
    let at_dir = match &explicit_file {
        Some(f) => owning_folder(f),
        None => {
            if at_path.exists() && !at_path.is_dir() {
                return die(format_args!("{} is not a directory", at_path.display()), 2);
            }
            at_path.clone()
        }
    };

    if role == Role::Package
        && let Err(code) = check_package_dir(&at_dir)
    {
        return code;
    }

    let existing = if at_dir.is_dir() {
        match levers_file_in(&at_dir) {
            Ok(f) => f,
            Err(e) => return die(e, 2),
        }
    } else {
        at_dir.join(LEVERS_FILE)
    };
    let target = explicit_file.unwrap_or_else(|| existing.clone());
    // Writing one form beside the other would leave the folder with both.
    if existing.is_file() && resolve(&existing) != resolve(&target) {
        return die(
            format_args!(
                "{} already exists — writing {} would leave both",
                existing.display(),
                target.display()
            ),
            1,
        );
    }
    if target.exists() && !force {
        return die(
            format_args!(
                "{} already exists — pass --force to overwrite",
                target.display()
            ),
            1,
        );
    }

    if no_interactive || !std::io::stdin().is_terminal() {
        return write(&target, template(role), role);
    }
    crate::tui::init_file(&target, role, Schema::get())
}

/// The checks a package file's folder must pass.
fn check_package_dir(at_dir: &Path) -> Result<(), ExitCode> {
    if !at_dir.exists() {
        return Err(die(format_args!("{} does not exist", at_dir.display()), 2));
    }
    let abs = resolve(at_dir);
    let Some(repo_root) = find_repo_root(&abs) else {
        return Err(die(
            format_args!(
                "{} is not inside a git repository — cannot detect monorepo root",
                at_dir.display()
            ),
            2,
        ));
    };
    if abs == repo_root {
        return Err(die(
            "refusing to scaffold a package file at the repo root — that's the root file",
            1,
        ));
    }
    let root_levers = levers_file_in(&repo_root).map_err(|e| die(e, 2))?;
    if !root_levers.exists() {
        return Err(die(
            format_args!(
                "no root .levers.toml at {} — run `levers init --role root --at {}` first",
                root_levers.display(),
                repo_root.display()
            ),
            2,
        ));
    }
    Ok(())
}

/// Write `text` to `target`, creating its folder, and report it.
pub fn write(target: &Path, text: &str, role: Role) -> ExitCode {
    match write_file(target, text) {
        Ok(()) => {
            println!("ok: wrote {} (role={})", target.display(), role.as_str());
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// Write `text` to `target`, creating its folder. `Err` is already reported.
pub fn write_file(target: &Path, text: &str) -> Result<(), ExitCode> {
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Err(die(
            format_args!("cannot create {}: {e}", parent.display()),
            2,
        ));
    }
    fs::write(target, text)
        .map_err(|e| die(format_args!("cannot write {}: {e}", target.display()), 2))
}
