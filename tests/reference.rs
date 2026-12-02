//! Replay the Python results in tests/reference/*.json against this binary.
//!
//! Each case builds a fresh repo from its setup steps (with TOML files), runs
//! one command, and compares the exit code and output. tests/reference/README.md
//! describes the case format. A case runs only once every command it uses,
//! in setup or under test, is listed in `PORTED`; the rest are skipped.
//! `LEVERS_REFERENCE_ALL=1 cargo test --test reference -- --nocapture` runs
//! every case anyway, to see how far the port has to go.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value as Json;

/// Commands the Rust binary implements so far. Grows each phase.
const PORTED: &[&str] = &[
    "list-enums",
    "validate",
    "get",
    "merge-strictest",
    "detect-packages",
    "mode",
    "mode list",
    "mode set",
    "mode clear",
    "set",
    "init",
];

/// Cases whose recorded result is known not to carry over, by "group/name".
const EXPECTED_DIFFERENCES: &[(&str, &str)] = &[(
    "mode/no modes block",
    "Python points at templates/ on disk; Rust builds its templates in, so it points at `levers init` instead",
)];

const BIN: &str = env!("CARGO_BIN_EXE_levers");
const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "Test User"),
    ("GIT_AUTHOR_EMAIL", "test@example.com"),
    ("GIT_COMMITTER_NAME", "Test User"),
    ("GIT_COMMITTER_EMAIL", "test@example.com"),
];

fn to_toml_names(s: &str) -> String {
    s.replace("levers.yml", "levers.toml")
}

fn levers_file(repo: &Path, at: &str) -> PathBuf {
    let folder = repo.join(at);
    let config = folder.join(".config").join("levers.toml");
    if config.is_file() {
        config
    } else {
        folder.join(".levers.toml")
    }
}

fn command(
    program: &str,
    cwd: &Path,
    args: &[String],
    extra_env: &BTreeMap<String, String>,
) -> Command {
    let mut c = Command::new(program);
    c.args(args).current_dir(cwd).stdin(Stdio::null());
    for (k, v) in GIT_ENV {
        c.env(k, v);
    }
    for (k, v) in extra_env {
        c.env(k, v);
    }
    c
}

fn strings(v: &Json) -> Vec<String> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|s| s.as_str().expect("string").to_string())
        .collect()
}

fn env_map(step: &Json) -> BTreeMap<String, String> {
    step.get("env")
        .and_then(Json::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn toml_value(v: &Json) -> toml_edit::Item {
    match v {
        Json::String(s) => toml_edit::value(s.as_str()),
        Json::Number(n) => toml_edit::value(n.as_i64().expect("whole number")),
        other => panic!("file_set value must be text or a whole number, got {other}"),
    }
}

fn edit_levers_file(repo: &Path, arg: &Json, set: Option<&Json>) {
    let path = levers_file(repo, arg["at"].as_str().unwrap());
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    let key = arg["key"].as_str().unwrap();
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last().unwrap();
    let mut table = doc.as_table_mut();
    for p in parents {
        if !table.get(p).is_some_and(toml_edit::Item::is_table) {
            table.insert(p, toml_edit::table());
        }
        table = table[p].as_table_mut().unwrap();
    }
    match set {
        Some(v) => {
            table.insert(last, toml_value(v));
        }
        None => {
            table.remove(last);
        }
    }
    fs::write(&path, doc.to_string()).unwrap();
}

fn apply_step(repo: &Path, step: &Json) -> Result<(), String> {
    if let Some(name) = step.get("template") {
        let dest = repo.join(step["at"].as_str().unwrap()).join(".levers.toml");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let src = Path::new(MANIFEST_DIR)
            .join("templates")
            .join(format!("{}.toml", name.as_str().unwrap()));
        fs::copy(src, dest).unwrap();
        return Ok(());
    }
    let (kind, arg) = step.as_object().unwrap().iter().next().unwrap();
    match kind.as_str() {
        "levers" => {
            let args: Vec<String> = strings(arg).iter().map(|a| to_toml_names(a)).collect();
            let out = command(BIN, repo, &args, &BTreeMap::new())
                .output()
                .unwrap();
            if !out.status.success() {
                return Err(format!(
                    "setup `levers {}` failed: {}",
                    args.join(" "),
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        "file_set" => edit_levers_file(repo, arg, Some(&arg["value"])),
        "file_del" => edit_levers_file(repo, arg, None),
        "move_to_config" | "copy_to_config" => {
            let folder = repo.join(arg.as_str().unwrap());
            fs::create_dir_all(folder.join(".config")).unwrap();
            let (from, to) = (
                folder.join(".levers.toml"),
                folder.join(".config").join("levers.toml"),
            );
            if kind == "move_to_config" {
                fs::rename(from, to).unwrap();
            } else {
                fs::copy(from, to).unwrap();
            }
        }
        "mkdir" => fs::create_dir_all(repo.join(arg.as_str().unwrap())).unwrap(),
        "write" => {
            let path = repo.join(arg["path"].as_str().unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, arg["content"].as_str().unwrap()).unwrap();
        }
        "pre_commit_hook" => {
            let hook = repo.join(".git/hooks/pre-commit");
            fs::create_dir_all(hook.parent().unwrap()).unwrap();
            fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        "git" => {
            let out = command("git", repo, &strings(arg), &env_map(step))
                .output()
                .unwrap();
            if !out.status.success() {
                return Err(format!(
                    "setup git {arg} failed: {}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        other => panic!("unknown setup step {other:?}"),
    }
    Ok(())
}

/// The command an argument list runs: `mode set` and the like for `mode`'s
/// subcommands, else the first argument.
fn command_name(args: &Json) -> String {
    let first = args[0].as_str().unwrap();
    match args.get(1).and_then(Json::as_str) {
        Some(sub @ ("set" | "clear" | "list")) if first == "mode" => format!("mode {sub}"),
        _ => first.to_string(),
    }
}

/// Every `levers` command a case runs, in setup and under test.
fn commands_used(case: &Json) -> Vec<String> {
    let mut out = vec![command_name(&case["args"])];
    for step in case["setup"].as_array().unwrap() {
        if let Some(args) = step.get("levers") {
            out.push(command_name(args));
        }
    }
    out
}

fn normalize(text: &str, repo: &Path) -> String {
    let mut s = text.replace(&repo.display().to_string(), "<repo>");
    s = s.replace(MANIFEST_DIR, "<levers>");
    // `(123d old)` → `(<N>d old)`
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(i) = rest.find('(') {
        out += &rest[..i];
        let tail = &rest[i + 1..];
        let digits = tail.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && tail[digits..].starts_with("d old)") {
            out += "(<N>d old)";
            rest = &tail[digits + "d old)".len()..];
        } else {
            out += "(";
            rest = tail;
        }
    }
    out + rest
}

/// Run one case; `Err` describes how it differs.
fn run_case(case: &Json) -> Result<(), String> {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().canonicalize().unwrap();
    if case["git"].as_bool().unwrap() {
        let out = command(
            "git",
            &repo,
            &["init".into(), "-q".into()],
            &BTreeMap::new(),
        )
        .output()
        .unwrap();
        assert!(out.status.success());
    }
    for step in case["setup"].as_array().unwrap() {
        apply_step(&repo, step)?;
    }
    let cwd = repo.join(case["cwd"].as_str().unwrap());
    fs::create_dir_all(&cwd).unwrap();
    let args: Vec<String> = strings(&case["args"])
        .iter()
        .map(|a| to_toml_names(a))
        .collect();
    let out = command(BIN, &cwd, &args, &BTreeMap::new())
        .output()
        .unwrap();
    let stdout = normalize(&String::from_utf8_lossy(&out.stdout), &repo);
    let stderr = normalize(&String::from_utf8_lossy(&out.stderr), &repo);

    let mut diffs = Vec::new();
    let want_exit = case["exit"].as_i64().unwrap();
    let got_exit = i64::from(out.status.code().unwrap_or(-1));
    if want_exit != got_exit {
        diffs.push(format!("exit: want {want_exit}, got {got_exit}"));
    }
    if let Some(want) = case.get("stdout_json") {
        match serde_json::from_str::<Json>(&stdout) {
            // Compare serialized: JSON map equality ignores key order, and order counts.
            Ok(got)
                if serde_json::to_string(&got).unwrap() == serde_json::to_string(want).unwrap() => {
            }
            Ok(got) => diffs.push(format!(
                "stdout json:\n  want {}\n  got  {}",
                serde_json::to_string(want).unwrap(),
                serde_json::to_string(&got).unwrap()
            )),
            Err(e) => diffs.push(format!("stdout is not JSON ({e}):\n{stdout}")),
        }
    } else {
        let want = to_toml_names(case["stdout"].as_str().unwrap());
        if want != stdout {
            diffs.push(format!("stdout:\n--- want\n{want}--- got\n{stdout}---"));
        }
    }
    let want_err = to_toml_names(case["stderr"].as_str().unwrap());
    if want_err != stderr {
        diffs.push(format!("stderr:\n--- want\n{want_err}--- got\n{stderr}---"));
    }
    if diffs.is_empty() {
        Ok(())
    } else {
        Err(diffs.join("\n"))
    }
}

#[test]
fn reference_cases() {
    let dir = Path::new(MANIFEST_DIR).join("tests").join("reference");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();

    let run_all = std::env::var_os("LEVERS_REFERENCE_ALL").is_some();
    let (mut passed, mut skipped, mut failures) = (0, 0, Vec::new());
    for file in files {
        let group: Json = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let group_name = group["group"].as_str().unwrap();
        for case in group["cases"].as_array().unwrap() {
            let id = format!("{group_name}/{}", case["name"].as_str().unwrap());
            let ported = commands_used(case)
                .iter()
                .all(|c| PORTED.contains(&c.as_str()));
            if (!ported && !run_all) || EXPECTED_DIFFERENCES.iter().any(|(d, _)| *d == id) {
                skipped += 1;
                continue;
            }
            match run_case(case) {
                Ok(()) => passed += 1,
                Err(diff) => failures.push(format!("✗ {id}\n{diff}")),
            }
        }
    }
    eprintln!(
        "reference cases: {passed} passed, {} failed, {skipped} skipped (not yet ported, or a known difference)",
        failures.len()
    );
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}
