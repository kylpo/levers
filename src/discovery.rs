//! Finding levers files: a folder's own file, the repo root, packages.

use std::fs;
use std::path::{Path, PathBuf};

pub const LEVERS_FILE: &str = ".levers.toml";
pub const CONFIG_DIR: &str = ".config";
pub const CONFIG_FILE: &str = "levers.toml";

/// Folders the package walk never enters.
const SKIP_DIRS: &[&str] = &[".git", "node_modules", ".build", "DerivedData", ".venv"];

/// The levers file for `folder`: `.config/levers.toml` if it exists, else
/// `.levers.toml` (whether or not that exists, so callers can report it
/// missing). `Err` when both exist.
pub fn levers_file_in(folder: &Path) -> Result<PathBuf, String> {
    let config = folder.join(CONFIG_DIR).join(CONFIG_FILE);
    let plain = folder.join(LEVERS_FILE);
    if config.is_file() {
        if plain.is_file() {
            return Err(format!(
                "{} has both {} and {} — keep one",
                folder.display(),
                config.display(),
                plain.display()
            ));
        }
        return Ok(config);
    }
    Ok(plain)
}

/// The folder a levers file configures: `.config/levers.toml` configures the
/// folder above `.config`.
pub fn owning_folder(levers_file: &Path) -> PathBuf {
    let parent = levers_file.parent().unwrap_or(Path::new(""));
    let is_config = levers_file.file_name().is_some_and(|n| n == CONFIG_FILE)
        && parent.file_name().is_some_and(|n| n == CONFIG_DIR);
    if is_config {
        parent.parent().unwrap_or(Path::new("")).to_path_buf()
    } else {
        parent.to_path_buf()
    }
}

/// When `folder` has no TOML levers file but still has a YAML one, a hint
/// saying so. levers never reads the YAML file.
pub fn old_yaml_hint(folder: &Path) -> Option<String> {
    [
        (folder.join(".levers.yml"), LEVERS_FILE),
        (
            folder.join(CONFIG_DIR).join("levers.yml"),
            ".config/levers.toml",
        ),
    ]
    .into_iter()
    .find(|(old, _)| old.is_file())
    .map(|(old, new)| {
        format!(
            "found {}; levers now reads TOML — rewrite it as {new}",
            old.display()
        )
    })
}

/// `message`, followed by the old-YAML hint for `folder` when there is one.
pub fn with_yaml_hint(message: String, folder: &Path) -> String {
    match old_yaml_hint(folder) {
        Some(hint) => format!("{message} ({hint})"),
        None => message,
    }
}

/// Resolve a `--at` / path argument to a levers file: a file is used as is,
/// a directory gives its levers file, and nothing means the working directory.
/// A path that doesn't exist is returned unchanged, to be reported missing.
pub fn resolve_levers_path(at: Option<&Path>) -> Result<PathBuf, String> {
    let target = match at {
        Some(p) => p.to_path_buf(),
        None => cwd(),
    };
    if target.is_dir() {
        return levers_file_in(&target);
    }
    Ok(target)
}

pub fn cwd() -> PathBuf {
    std::env::current_dir().expect("working directory")
}

/// `p` made absolute and resolved through symlinks, like Python's
/// `Path.resolve()`: the longest existing prefix is resolved, and the rest is
/// appended as written (minus `.`; `..` steps up).
pub fn resolve(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd().join(p)
    };
    if let Ok(real) = abs.canonicalize() {
        return real;
    }
    let mut existing = abs.as_path();
    let mut rest = Vec::new();
    while existing.canonicalize().is_err() {
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                existing = parent;
            }
            _ => return abs,
        }
    }
    let mut out = existing.canonicalize().expect("checked above");
    for part in rest.iter().rev() {
        out.push(part);
    }
    out
}

/// Walk up from `start` to the first folder holding `.git`.
pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Walk up from `start` (a file's folder, or `start` itself), stopping below
/// `repo_root`, to the first folder with a levers file.
pub fn find_package_levers(start: &Path, repo_root: &Path) -> Result<Option<PathBuf>, String> {
    let first = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent().unwrap_or(start).to_path_buf()
    };
    let root = resolve(repo_root);
    let mut d = resolve(&first);
    loop {
        if d == root || d.parent().is_none() {
            return Ok(None);
        }
        let candidate = levers_file_in(&d)?;
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
        d = d.parent().expect("checked above").to_path_buf();
    }
}

/// Every folder under `repo_root`, other than the root, that holds a
/// `.levers.toml` or `.config/levers.toml`. Sorted.
pub fn discover_packages(repo_root: &Path) -> Vec<PathBuf> {
    let root = resolve(repo_root);
    let mut out = Vec::new();
    walk(repo_root, &root, &mut out);
    out.sort();
    out.dedup();
    out
}

fn walk(d: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    if d.file_name()
        .is_some_and(|n| SKIP_DIRS.iter().any(|s| n == *s))
    {
        return;
    }
    let Ok(entries) = fs::read_dir(d) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, root, out);
            continue;
        }
        let name = entry.file_name();
        let is_config = name == CONFIG_FILE && d.file_name().is_some_and(|n| n == CONFIG_DIR);
        if name == LEVERS_FILE || is_config {
            let folder = owning_folder(&path);
            if resolve(&folder) != *root {
                out.push(folder);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owning_folder_skips_config() {
        assert_eq!(
            owning_folder(Path::new("a/b/.config/levers.toml")),
            Path::new("a/b")
        );
        assert_eq!(
            owning_folder(Path::new("a/b/.levers.toml")),
            Path::new("a/b")
        );
        assert_eq!(owning_folder(Path::new("a/other.toml")), Path::new("a"));
    }

    #[test]
    fn prefers_config_and_rejects_both() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        assert_eq!(levers_file_in(d).unwrap(), d.join(LEVERS_FILE));
        fs::create_dir(d.join(CONFIG_DIR)).unwrap();
        fs::write(d.join(CONFIG_DIR).join(CONFIG_FILE), "").unwrap();
        assert_eq!(
            levers_file_in(d).unwrap(),
            d.join(CONFIG_DIR).join(CONFIG_FILE)
        );
        fs::write(d.join(LEVERS_FILE), "").unwrap();
        assert!(levers_file_in(d).unwrap_err().contains("has both"));
    }

    #[test]
    fn hints_at_old_yaml() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(old_yaml_hint(tmp.path()), None);
        fs::write(tmp.path().join(".levers.yml"), "").unwrap();
        let hint = old_yaml_hint(tmp.path()).unwrap();
        assert!(hint.ends_with("rewrite it as .levers.toml"), "{hint}");
    }
}
