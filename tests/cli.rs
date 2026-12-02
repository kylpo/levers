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

fn read(r: &Repo, rel: &str) -> String {
    fs::read_to_string(r.root.join(rel)).unwrap()
}

#[test]
fn set_changes_only_that_line() {
    let r = Repo::new();
    r.template("single", ".");
    let before = read(&r, ".levers.toml");
    assert!(r.run(&["set", "ci_gate", "gates_merge"]).status.success());
    let after = read(&r, ".levers.toml");
    // Only the lever line: the prototype mode's own `ci_gate` override stays.
    assert_eq!(
        after,
        before.replacen("ci_gate = \"none\"", "ci_gate = \"gates_merge\"", 1)
    );
}

#[test]
fn set_numbers_are_written_bare() {
    let r = Repo::new();
    r.template("single", ".");
    assert!(r.run(&["set", "ci_retry", "2"]).status.success());
    assert!(read(&r, ".levers.toml").contains("\nci_retry = 2\n"));
}

#[test]
fn set_unchanged_leaves_the_file_alone() {
    let r = Repo::new();
    r.template("single", ".");
    let path = r.root.join(".levers.toml");
    // Single quotes would be rewritten if the file were re-serialized.
    let text = read(&r, ".levers.toml").replace("ci_gate = \"none\"", "ci_gate = 'none'");
    fs::write(&path, &text).unwrap();
    let o = r.run(&["set", "ci_gate", "none"]);
    assert!(stdout(&o).ends_with("ci_gate = none (unchanged)\n"));
    assert_eq!(read(&r, ".levers.toml"), text);
}

#[test]
fn set_adds_a_new_lever_next_to_its_schema_neighbours() {
    let r = Repo::new();
    r.template("single", ".");
    let before = read(&r, ".levers.toml");
    assert!(r.run(&["set", "settle_up", "gate"]).status.success());
    // settle_up follows spec_graders in the schema.
    assert_eq!(
        read(&r, ".levers.toml"),
        before.replace(
            "spec_graders = 1\n",
            "spec_graders = 1\nsettle_up = \"gate\"\n"
        )
    );
}

#[test]
fn mode_set_then_clear_restores_the_file() {
    let r = Repo::new();
    r.template("single", ".");
    let before = read(&r, ".levers.toml");
    assert!(r.run(&["mode", "set", "prototype"]).status.success());
    assert_eq!(
        read(&r, ".levers.toml"),
        before.replace("mode = \"\"", "mode = \"prototype\"")
    );
    assert!(r.run(&["mode", "clear"]).status.success());
    assert_eq!(read(&r, ".levers.toml"), before);
}

#[test]
fn init_writes_the_template_verbatim() {
    let r = Repo::new();
    assert!(r.run(&["init", "--no-interactive"]).status.success());
    assert_eq!(
        read(&r, ".levers.toml"),
        fs::read_to_string(Path::new(TEMPLATES).join("single.toml")).unwrap()
    );
    let o = r.run(&["validate"]);
    assert!(o.status.success(), "{}", stdout(&o));
}

#[test]
fn every_template_validates_in_its_role() {
    let r = Repo::monorepo();
    r.template("package", "packages/shared");
    let o = r.run(&["validate"]);
    assert!(o.status.success(), "{}", stdout(&o));
    let single = Repo::new();
    single.template("single", ".");
    assert!(single.run(&["validate"]).status.success());
}

#[test]
fn init_into_config() {
    let r = Repo::new();
    assert!(
        r.run(&["init", "--no-interactive", "--at", ".config/levers.toml"])
            .status
            .success()
    );
    assert!(r.root.join(".config/levers.toml").is_file());
    assert!(!r.root.join(".levers.toml").exists());
    assert_eq!(r.run(&["get", "ci_gate"]).status.code(), Some(0));
}

#[test]
fn mode_list_without_modes_points_at_init() {
    // The Rust side of the reference case "mode/no modes block".
    let r = Repo::new();
    fs::write(r.root.join(".levers.toml"), "ci_gate = \"none\"\n").unwrap();
    let o = r.run(&["mode", "list"]);
    assert!(o.status.success());
    assert_eq!(
        stdout(&o),
        "(no modes defined in this project)\n\
         a fresh `levers init --no-interactive --at <dir>` file ends with a default [modes.*] block to copy in\n"
    );
}

const GATE: &str = "on:\n  workflow_call:\njobs:\n  read:\n    runs-on: ubuntu-latest\n    steps:\n      - run: levers get ci_gate\n";

fn audit_root_with(workflow: &str) -> String {
    let r = Repo::monorepo();
    let wf = r.root.join(".github/workflows");
    fs::create_dir_all(&wf).unwrap();
    fs::write(wf.join("ci-gate.yml"), GATE).unwrap();
    fs::write(wf.join("lint.yaml"), workflow).unwrap();
    stdout(&r.run(&["audit", "--root"]))
}

#[test]
fn audit_reads_a_multi_line_if_in_a_workflow() {
    let gated = "on:\n  push:\njobs:\n  ci-gate:\n    uses: ./.github/workflows/ci-gate.yml\n  lint:\n    needs: ci-gate\n    if: >-\n      needs.ci-gate.outputs.enabled == 'true'\n      && github.event_name == 'push'\n    runs-on: ubuntu-latest\n    steps:\n      - run: make lint\n";
    assert!(audit_root_with(gated).contains("no drift detected"));
    let ungated = gated.replace("needs.ci-gate.outputs.enabled", "github.ref");
    assert!(audit_root_with(&ungated).contains("ci_gate"));
}

#[test]
fn audit_ignores_a_workflow_that_isnt_valid_yaml() {
    // An unparseable workflow counts as ungated, as in Python.
    let out = audit_root_with("on:\n  push:\njobs: [unclosed\n");
    assert!(out.contains("declared `ci_gate: none`"), "{out}");
}
