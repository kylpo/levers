//! Behavior the Python reference doesn't cover: TOML output, the old-YAML
//! hint, and other things new in the Rust rewrite.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_levers");
const TEMPLATES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/templates");

struct Repo {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Repo {
    fn new() -> Repo {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(&root)
                .status()
                .unwrap()
                .success()
        );
        Repo { _tmp: tmp, root }
    }

    fn monorepo() -> Repo {
        let r = Repo::new();
        r.template("root", ".");
        r.template("package", "apps/mobile");
        r
    }

    fn template(&self, name: &str, at: &str) {
        let dir = self.root.join(at);
        fs::create_dir_all(&dir).unwrap();
        fs::copy(
            Path::new(TEMPLATES).join(format!("{name}.toml")),
            dir.join(".levers.toml"),
        )
        .unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

#[test]
fn get_full_view_is_toml_with_a_header_in_schema_order() {
    let r = Repo::monorepo();
    let o = r.run(&["get", "--at", "apps/mobile"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "# Synthesized by `levers get` for apps/mobile");
    assert!(lines[1].starts_with("# Root: ") && lines[1].ends_with("/.levers.toml"));
    assert!(lines[2].ends_with("apps/mobile/.levers.toml"));
    assert_eq!(lines[3], "# Mode: (none)");
    assert_eq!(lines[4], "# Keys: (all)");
    // Schema order: lifecycle_stage is the schema's first lever.
    assert_eq!(lines[5], "lifecycle_stage = \"pre_launch\"");
    // Numbers stay numbers; stage-filled levers are included.
    assert!(lines.contains(&"ac_graders = 1"));
    assert!(lines.contains(&"code_review = \"advisory\""));
    // The view parses as TOML.
    let parsed: toml::Table = out.parse().unwrap();
    assert_eq!(parsed["ci_gate"].as_str(), Some("none"));
}

#[test]
fn get_keys_view_follows_the_keys_order() {
    let r = Repo::monorepo();
    let o = r.run(&[
        "get",
        "--at",
        "apps/mobile",
        "--keys",
        "ci_gate,lifecycle_stage",
    ]);
    let out = stdout(&o);
    let body: Vec<&str> = out.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(
        body,
        ["ci_gate = \"none\"", "lifecycle_stage = \"pre_launch\""]
    );
    assert!(out.contains("# Keys: ci_gate,lifecycle_stage\n"));
}

#[test]
fn merge_strictest_view_is_toml() {
    let r = Repo::monorepo();
    let o = r.run(&["merge-strictest", "apps/mobile", ".", "--keys", "ci_gate"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.starts_with("# Synthesized by `levers merge-strictest` across 2 path(s)\n"));
    assert!(
        out.ends_with("# Keys: ci_gate\nci_gate = \"none\"\n"),
        "{out}"
    );
}

#[test]
fn an_old_yaml_file_gets_a_hint() {
    let r = Repo::new();
    fs::write(r.root.join(".levers.yml"), "ci_gate: none\n").unwrap();
    for args in [&["get", "ci_gate"][..], &["validate"], &["mode"]] {
        let o = r.run(args);
        assert!(!o.status.success());
        assert!(
            stderr(&o).contains("levers now reads TOML — rewrite it as .levers.toml"),
            "{args:?}: {}",
            stderr(&o)
        );
    }
}

#[test]
fn an_old_yaml_file_in_config_gets_a_hint() {
    let r = Repo::new();
    fs::create_dir(r.root.join(".config")).unwrap();
    fs::write(r.root.join(".config/levers.yml"), "ci_gate: none\n").unwrap();
    let o = r.run(&["get", "ci_gate"]);
    assert!(
        stderr(&o).contains("rewrite it as .config/levers.toml"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn a_text_value_for_a_numeric_lever_is_invalid() {
    let r = Repo::new();
    r.template("single", ".");
    let path = r.root.join(".levers.toml");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("ac_graders = 1", "ac_graders = \"1\"");
    fs::write(&path, text).unwrap();
    let o = r.run(&["validate"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stdout(&o).contains("ac_graders: invalid value '1' — allowed: 1, 2, 3, 4, 5"));
}

#[test]
fn a_toml_syntax_error_is_reported() {
    let r = Repo::new();
    fs::write(r.root.join(".levers.toml"), "ci_gate = \n").unwrap();
    let o = r.run(&["validate"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stdout(&o).contains(": failed to parse: "), "{}", stdout(&o));
    let o = r.run(&["get", "ci_gate"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("failed to parse"), "{}", stderr(&o));
}

#[test]
fn list_enums_toml_and_json() {
    let r = Repo::new();
    let o = r.run(&["list-enums", "--key", "ci_retry", "--format", "toml"]);
    assert_eq!(
        stdout(&o),
        "ci_retry = [\"off\", 1, 2, 3, \"until_fixed\"]\n"
    );
    let o = r.run(&["list-enums", "--format", "toml"]);
    let parsed: toml::Table = stdout(&o).parse().unwrap();
    assert_eq!(parsed["ac_graders"].as_array().unwrap().len(), 5);
    let o = r.run(&["list-enums", "--format", "json", "--role", "package"]);
    let parsed: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(parsed["lifecycle_stage"][0], "prototype");
    assert!(parsed.get("team_mode").is_none());
}

#[test]
fn yaml_format_is_gone() {
    let r = Repo::monorepo();
    assert_eq!(r.run(&["get", "--format", "yaml"]).status.code(), Some(2));
    assert_eq!(
        r.run(&["list-enums", "--format", "yaml"]).status.code(),
        Some(2)
    );
}
