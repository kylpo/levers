#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.12"
# dependencies = ["ruamel.yaml>=0.18"]
# ///
"""Record the Python `levers` results the Rust rewrite must reproduce.

Each case builds a fresh git repo from format-neutral setup steps, runs one
`levers` command, and stores its exit code and output. The Rust tests replay
the same cases against TOML files. See README.md beside this file for the
step vocabulary and how outputs are normalized.

    tests/reference/record.py           # rewrite tests/reference/*.json
    tests/reference/record.py --check   # re-run and fail if anything differs
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from ruamel.yaml import YAML

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
LEVERS = Path(os.environ.get("LEVERS_BIN", REPO / "levers"))
TEMPLATES = REPO / "templates"
LEVERS_FILE = ".levers.yml"
CONFIG_FILE = Path(".config") / "levers.yml"

_yaml = YAML(typ="rt")

# ---------------------------------------------------------------------------
# Setup steps
# ---------------------------------------------------------------------------

SINGLE = [{"template": "single", "at": "."}]
MONO = [
    {"template": "root", "at": "."},
    {"template": "package", "at": "apps/mobile"},
    {"template": "package", "at": "packages/shared"},
]
COMMIT = [{"git": ["add", "-A"]}, {"git": ["commit", "-q", "-m", "init"]}]


def levers(*args: str) -> dict:
    return {"levers": list(args)}


def file_set(at: str, key: str, value) -> dict:
    return {"file_set": {"at": at, "key": key, "value": value}}


def file_del(at: str, key: str) -> dict:
    return {"file_del": {"at": at, "key": key}}


def write(path: str, content: str) -> dict:
    return {"write": {"path": path, "content": content}}


def _levers_file(repo: Path, at: str) -> Path:
    folder = repo / at
    config = folder / CONFIG_FILE
    return config if config.is_file() else folder / LEVERS_FILE


def _git_env(repo: Path, extra: dict | None = None) -> dict:
    env = dict(os.environ)
    env.update(_ISOLATED_GIT)
    env.update(extra or {})
    return env


def apply_step(repo: Path, step: dict) -> None:
    if "template" in step:
        dest = repo / step["at"] / LEVERS_FILE
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(TEMPLATES / f"{step['template']}.yml", dest)
        return
    kind = next(iter(step))
    arg = step[kind]
    if kind == "levers":
        r = subprocess.run([str(LEVERS), *arg], cwd=repo, capture_output=True, text=True,
                           env=_git_env(repo))
        if r.returncode != 0:
            raise RuntimeError(f"setup step {arg} failed: {r.stderr}")
    elif kind in ("file_set", "file_del"):
        target = _levers_file(repo, arg["at"])
        data = _yaml.load(target.read_text()) or {}
        *parents, last = arg["key"].split(".")
        node = data
        for p in parents:
            if not isinstance(node.get(p), dict):
                node[p] = {}
            node = node[p]
        if kind == "file_set":
            node[last] = arg["value"]
        else:
            del node[last]
        with target.open("w") as f:
            _yaml.dump(data, f)
    elif kind == "move_to_config":
        folder = repo / arg
        (folder / ".config").mkdir(exist_ok=True)
        (folder / LEVERS_FILE).rename(folder / CONFIG_FILE)
    elif kind == "copy_to_config":
        folder = repo / arg
        (folder / ".config").mkdir(exist_ok=True)
        shutil.copy(folder / LEVERS_FILE, folder / CONFIG_FILE)
    elif kind == "mkdir":
        (repo / arg).mkdir(parents=True, exist_ok=True)
    elif kind == "write":
        path = repo / arg["path"]
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(arg["content"])
    elif kind == "pre_commit_hook":
        hook = repo / ".git" / "hooks" / "pre-commit"
        hook.parent.mkdir(parents=True, exist_ok=True)
        hook.write_text("#!/bin/sh\nexit 0\n")
        hook.chmod(0o755)
    elif kind == "git":
        subprocess.run(["git", *arg], cwd=repo, check=True, capture_output=True,
                       env=_git_env(repo, step.get("env")))
    else:
        raise ValueError(f"unknown step: {kind}")


_ISOLATED_GIT = {
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Test User",
    "GIT_AUTHOR_EMAIL": "test@example.com",
    "GIT_COMMITTER_NAME": "Test User",
    "GIT_COMMITTER_EMAIL": "test@example.com",
}

# ---------------------------------------------------------------------------
# Cases
# ---------------------------------------------------------------------------

GATE_WORKFLOW = """on:
  workflow_call:
    outputs:
      enabled:
        value: ${{ jobs.read.outputs.enabled }}
jobs:
  read:
    runs-on: ubuntu-latest
    steps:
      - run: levers get ci_gate
"""


def gated_workflow(extra_job: str = "") -> str:
    return (
        "on:\n  push:\n  pull_request:\njobs:\n"
        "  ci-gate:\n    uses: ./.github/workflows/ci-gate.yml\n"
        "  lint:\n    needs: ci-gate\n"
        "    if: needs.ci-gate.outputs.enabled == 'true'\n"
        "    runs-on: ubuntu-latest\n    steps:\n      - run: ci/lint.sh\n"
        + extra_job
    )


PUSH_WORKFLOW = (
    "on:\n  push:\n    branches: [main]\njobs:\n  t:\n    runs-on: ubuntu-latest\n"
    "    steps:\n      - run: echo hi\n"
)
OLD = {"GIT_COMMITTER_DATE": "2020-01-01T00:00:00Z", "GIT_AUTHOR_DATE": "2020-01-01T00:00:00Z"}


def case(name: str, setup: list[dict], *args: str, cwd: str = ".", git: bool = True) -> dict:
    return {"name": name, "git": git, "setup": setup, "cwd": cwd, "args": list(args)}


def cases() -> dict[str, list[dict]]:
    groups: dict[str, list[dict]] = {}

    groups["list_enums"] = [
        case("all", [], "list-enums"),
        case("one key", [], "list-enums", "--key", "ci_retry"),
        case("role package", [], "list-enums", "--role", "package"),
        case("role root", [], "list-enums", "--role", "root"),
        case("unknown key", [], "list-enums", "--key", "nope"),
    ]

    groups["validate"] = [
        case("single template", SINGLE, "validate"),
        case("monorepo walk", MONO, "validate"),
        case("monorepo walk, package declares repo key",
             MONO + [file_set("apps/mobile", "team_mode", "solo")], "validate"),
        case("monorepo walk, root declares package key",
             MONO + [file_set(".", "lifecycle_stage", "prototype")], "validate"),
        case("explicit role single on monorepo root", MONO,
             "validate", "--role", "single", ".levers.yml"),
        case("explicit role root", MONO, "validate", "--role", "root", ".levers.yml"),
        case("explicit role package", MONO,
             "validate", "--role", "package", "apps/mobile/.levers.yml"),
        case("file path defaults to role single", SINGLE, "validate", ".levers.yml"),
        case("directory argument walks", MONO, "validate", "."),
        case("unknown key", SINGLE + [file_set(".", "bogus_key", "x")], "validate"),
        case("invalid value", SINGLE + [file_set(".", "ci_gate", "sometimes")], "validate"),
        case("numeric value accepted", SINGLE + [file_set(".", "ci_retry", 2)], "validate"),
        case("numeric value as text rejected",
             SINGLE + [file_set(".", "ci_retry", "2")], "validate"),
        case("missing required key", SINGLE + [file_del(".", "team_mode")], "validate"),
        case("several errors at once",
             SINGLE + [file_del(".", "team_mode"), file_set(".", "ci_gate", "x"),
                       file_set(".", "bogus", "y")], "validate"),
        case("active mode not defined", SINGLE + [file_set(".", "mode", "nosuch")], "validate"),
        case("active mode defined", SINGLE + [file_set(".", "mode", "prototype")], "validate"),
        case("modes not a mapping", SINGLE + [file_set(".", "modes", "x")], "validate"),
        case("mode entry not a mapping", SINGLE + [file_set(".", "modes.foo", "x")], "validate"),
        case("mode entry missing overrides",
             SINGLE + [file_set(".", "modes.foo.label", "Foo")], "validate"),
        case("mode entry unknown field",
             SINGLE + [file_set(".", "modes.prototype.color", "red")], "validate"),
        case("mode override unknown key",
             SINGLE + [file_set(".", "modes.prototype.overrides.bogus", "x")], "validate"),
        case("mode override invalid value",
             SINGLE + [file_set(".", "modes.prototype.overrides.ci_gate", "sometimes")],
             "validate"),
        case("mode override of reserved key",
             SINGLE + [file_set(".", "modes.prototype.overrides.mode", "x")], "validate"),
        case("mode at package file, explicit role",
             MONO + [file_set("apps/mobile", "mode", "prototype")],
             "validate", "--role", "package", "apps/mobile/.levers.yml"),
        case("mode at package file, walk",
             MONO + [file_set("apps/mobile", "mode", "prototype")], "validate"),
        case("no root file", [], "validate"),
        case(".config at root and package",
             MONO + [{"move_to_config": "."}, {"move_to_config": "apps/mobile"}], "validate"),
        case("both files at root", SINGLE + [{"copy_to_config": "."}], "validate"),
        case("both files in a package",
             MONO + [{"copy_to_config": "apps/mobile"}], "validate"),
    ]

    stages = []
    for stage in ("prototype", "pre_launch", "post_launch", "mature"):
        stages.append(case(f"stage {stage} fills safety levers",
                           SINGLE + [levers("set", "lifecycle_stage", stage)],
                           "get", "--format", "json"))

    groups["get"] = [
        case("single full view", SINGLE, "get", "--format", "json"),
        case("single raw key", SINGLE, "get", "ci_gate"),
        case("single numeric key", SINGLE + [levers("set", "ac_graders", "3")],
             "get", "ac_graders"),
        case("stage-filled raw key", SINGLE, "get", "settle_up"),
        case("keys filter", SINGLE, "get", "--keys", "ci_gate,team_mode,settle_up",
             "--format", "json"),
        case("keys filter with spaces", SINGLE, "get", "--keys", "ci_gate, team_mode",
             "--format", "json"),
        *stages,
        case("explicit value beats stage default",
             SINGLE + [levers("set", "code_review", "apply")], "get", "--format", "json"),
        case("disabled lever returns disabled_default",
             SINGLE + [levers("set", "ci_retry", "3")], "get", "ci_retry"),
        case("disabled lever in full view",
             SINGLE + [levers("set", "ci_retry", "3")], "get", "--format", "json"),
        case("enabled lever returns stored value",
             SINGLE + [levers("set", "ci_retry", "3"), levers("set", "ci_gate", "gates_merge")],
             "get", "ci_retry"),
        case("active mode full view", SINGLE + [levers("mode", "set", "prototype")],
             "get", "--format", "json"),
        case("active mode raw key", SINGLE + [levers("mode", "set", "prototype")],
             "get", "planning_horizon"),
        case("no-mode full view", SINGLE + [levers("mode", "set", "prototype")],
             "get", "--format", "json", "--no-mode"),
        case("no-mode raw key", SINGLE + [levers("mode", "set", "prototype")],
             "get", "planning_horizon", "--no-mode"),
        case("monorepo root view", MONO, "get", "--format", "json"),
        case("monorepo package view", MONO, "get", "--at", "apps/mobile", "--format", "json"),
        case("monorepo nested path", MONO + [{"mkdir": "apps/mobile/src"}],
             "get", "--at", "apps/mobile/src", "--format", "json"),
        case("monorepo file path in package", MONO + [write("apps/mobile/src/x.swift", "")],
             "get", "--at", "apps/mobile/src/x.swift", "--format", "json"),
        case("monorepo path that doesn't exist", MONO,
             "get", "--at", "apps/mobile/nope/x.swift", "--format", "json"),
        case("monorepo inherited raw key", MONO, "get", "ci_gate", "--at", "apps/mobile"),
        case("monorepo package override",
             MONO + [levers("set", "ci_gate", "gates_merge", "--at", "apps/mobile")],
             "get", "--at", "apps/mobile", "--format", "json"),
        case("monorepo sibling unaffected by override",
             MONO + [levers("set", "ci_gate", "gates_merge", "--at", "apps/mobile")],
             "get", "--at", "packages/shared", "--format", "json"),
        case("monorepo cwd inside package", MONO, "get", "--format", "json", cwd="apps/mobile"),
        case("repo-root option", MONO,
             "get", "ci_gate", "--at", "apps/mobile", "--repo-root", "."),
        case("unknown key", SINGLE, "get", "nope"),
        case("unknown key in --keys", SINGLE, "get", "--keys", "ci_gate,nope"),
        case("key with --keys", SINGLE, "get", "ci_gate", "--keys", "team_mode"),
        case("not in a git repo", SINGLE, "get", "ci_gate", git=False),
        case("path outside repo", SINGLE, "get", "ci_gate", "--at", "..", "--repo-root", "."),
        case("no root file", [], "get", "ci_gate"),
        case(".config at root", SINGLE + [{"move_to_config": "."}], "get", "ci_gate"),
        case(".config at root, --at root", SINGLE + [{"move_to_config": "."}],
             "get", "ci_gate", "--at", "."),
        case(".config in package",
             MONO + [{"move_to_config": "apps/mobile"},
                     levers("set", "lifecycle_stage", "mature", "--at", "apps/mobile")],
             "get", "--at", "apps/mobile", "--format", "json"),
        case("both files at root", SINGLE + [{"copy_to_config": "."}], "get", "ci_gate"),
        case("both files in package", MONO + [{"copy_to_config": "apps/mobile"}],
             "get", "ci_gate", "--at", "apps/mobile"),
    ]

    groups["merge_strictest"] = [
        case("picks strictest",
             MONO + [file_set("apps/mobile", "lifecycle_stage", "mature"),
                     file_set("packages/shared", "lifecycle_stage", "prototype")],
             "merge-strictest", "apps/mobile", "packages/shared", "--format", "json"),
        case("narrowed to keys",
             MONO + [file_set("apps/mobile", "lifecycle_stage", "mature"),
                     file_set("packages/shared", "lifecycle_stage", "prototype")],
             "merge-strictest", "apps/mobile", "packages/shared",
             "--keys", "lifecycle_stage,agent_auto_merge", "--format", "json"),
        case("same value shortcut for non-mergeable key", MONO,
             "merge-strictest", "apps/mobile", "packages/shared",
             "--keys", "versioning", "--format", "json"),
        case("diverging non-mergeable key",
             MONO + [levers("set", "versioning", "semver", "--at", "apps/mobile"),
                     levers("set", "versioning", "calver", "--at", "packages/shared")],
             "merge-strictest", "apps/mobile", "packages/shared", "--keys", "versioning"),
        case("single path", MONO, "merge-strictest", "apps/mobile", "--format", "json"),
        case("unknown key", MONO, "merge-strictest", "apps/mobile", "--keys", "nope"),
    ]

    groups["detect_packages"] = [
        case("one package", MONO, "detect-packages", "apps/mobile/src/x.swift"),
        case("two packages", MONO, "detect-packages", "packages/shared/y", "apps/mobile/x"),
        case("dedupe", MONO, "detect-packages", "apps/mobile/a", "apps/mobile/b"),
        case("root-only path", MONO, "detect-packages", "README.md"),
        case("single repo", SINGLE, "detect-packages", "src/x.swift"),
        case(".config package", MONO + [{"move_to_config": "apps/mobile"}],
             "detect-packages", "apps/mobile/x"),
        case("not in a git repo", SINGLE, "detect-packages", "x", git=False),
    ]

    groups["set"] = [
        case("change value", SINGLE, "set", "ci_gate", "gates_merge"),
        case("unchanged value", SINGLE, "set", "ci_gate", "none"),
        case("add stage-supplied key", SINGLE, "set", "settle_up", "gate"),
        case("numeric value", SINGLE, "set", "ci_retry", "2"),
        case("off and until_fixed", SINGLE, "set", "ci_retry", "until_fixed"),
        case("out-of-range number", SINGLE, "set", "ci_retry", "9"),
        case("invalid value", SINGLE, "set", "ci_gate", "sometimes"),
        case("unknown key", SINGLE, "set", "nope", "x"),
        case("key without value", SINGLE, "set", "ci_gate"),
        case("no args without a tty", SINGLE, "set"),
        case("no file", [], "set", "ci_gate", "none"),
        case("package via --at", MONO, "set", "lifecycle_stage", "mature", "--at", "apps/mobile"),
        case("explicit file path", SINGLE, "set", "ci_gate", "advisory", "--at", ".levers.yml"),
        case(".config at root", SINGLE + [{"move_to_config": "."}], "set", "ci_gate", "advisory"),
        case("both files", SINGLE + [{"copy_to_config": "."}], "set", "ci_gate", "advisory"),
        case("value after set",
             SINGLE + [levers("set", "settle_up", "gate"), levers("set", "ci_gate", "advisory")],
             "get", "--format", "json"),
    ]

    groups["mode"] = [
        case("show, none active", SINGLE, "mode"),
        case("list", SINGLE, "mode", "list"),
        case("set", SINGLE, "mode", "set", "prototype"),
        case("show, active", SINGLE + [levers("mode", "set", "prototype")], "mode"),
        case("list, active", SINGLE + [levers("mode", "set", "prototype")], "mode", "list"),
        case("set unknown", SINGLE, "mode", "set", "nosuch"),
        case("clear", SINGLE + [levers("mode", "set", "prototype")], "mode", "clear"),
        case("clear when none", SINGLE, "mode", "clear"),
        case("show after clear",
             SINGLE + [levers("mode", "set", "prototype"), levers("mode", "clear")], "mode"),
        case("monorepo from a package", MONO, "mode", "list", cwd="apps/mobile"),
        case("repo-root option", SINGLE, "mode", "--repo-root", "."),
        case("no modes block", SINGLE + [file_del(".", "modes")], "mode", "list"),
        case("no root file", [], "mode"),
        case("not in a git repo", SINGLE, "mode", git=False),
        case(".config at root", SINGLE + [{"move_to_config": "."}], "mode", "set", "greenfield"),
    ]

    groups["init"] = [
        case("single", [], "init", "--no-interactive"),
        case("single then validate", [levers("init", "--no-interactive")], "validate"),
        case("root", [], "init", "--no-interactive", "--role", "root"),
        case("already exists", SINGLE, "init", "--no-interactive"),
        case("force", SINGLE, "init", "--no-interactive", "--force"),
        case("package", MONO + [{"mkdir": "apps/web"}],
             "init", "--no-interactive", "--role", "package", "--at", "apps/web"),
        case("package then validate",
             MONO + [{"mkdir": "apps/web"},
                     levers("init", "--no-interactive", "--role", "package", "--at", "apps/web")],
             "validate"),
        case("package at repo root", MONO,
             "init", "--no-interactive", "--role", "package", "--at", "."),
        case("package without root file", [{"mkdir": "apps"}],
             "init", "--no-interactive", "--role", "package", "--at", "apps"),
        case("package outside git", [{"mkdir": "apps"}],
             "init", "--no-interactive", "--role", "package", "--at", "apps", git=False),
        case("package dir missing", MONO,
             "init", "--no-interactive", "--role", "package", "--at", "apps/nope"),
        case("at a file", [write("x.txt", "")], "init", "--no-interactive", "--at", "x.txt"),
        case(".config file path", [], "init", "--no-interactive", "--at", ".config/levers.yml"),
        case(".config then plain init",
             [levers("init", "--no-interactive", "--at", ".config/levers.yml")],
             "init", "--no-interactive"),
        case(".config second form refused", SINGLE,
             "init", "--no-interactive", "--force", "--at", ".config/levers.yml"),
    ]

    groups["audit"] = [
        case("clean monorepo", MONO + COMMIT, "audit"),
        case("clean single", SINGLE + COMMIT, "audit"),
        case("contradiction",
             MONO + [levers("set", "release_model", "continuous", "--at", "apps/mobile"),
                     levers("set", "release_cadence", "milestone", "--at", "apps/mobile")],
             "audit"),
        case("contradiction strict",
             MONO + [levers("set", "release_model", "continuous", "--at", "apps/mobile"),
                     levers("set", "release_cadence", "milestone", "--at", "apps/mobile")],
             "audit", "--strict"),
        case("root only ignores packages",
             MONO + [levers("set", "release_model", "continuous", "--at", "apps/mobile"),
                     levers("set", "release_cadence", "milestone", "--at", "apps/mobile")],
             "audit", "--root"),
        case("one package",
             MONO + [levers("set", "release_model", "continuous", "--at", "apps/mobile"),
                     levers("set", "release_cadence", "milestone", "--at", "apps/mobile")],
             "audit", "--package", "apps/mobile"),
        case("root and package together", MONO, "audit", "--root", "--package", "apps/mobile"),
        case("ci_gate none with push workflow",
             MONO + [write(".github/workflows/ci.yml", PUSH_WORKFLOW)], "audit", "--root"),
        case("ci_gate none, workflow gated on the lever",
             MONO + [write(".github/workflows/ci-gate.yml", GATE_WORKFLOW),
                     write(".github/workflows/lint.yml", gated_workflow())],
             "audit", "--root"),
        case("ci_gate none, a job the lever doesn't gate",
             MONO + [write(".github/workflows/ci-gate.yml", GATE_WORKFLOW),
                     write(".github/workflows/lint.yml", gated_workflow(
                         "  test:\n    runs-on: ubuntu-latest\n    steps:\n"
                         "      - run: ci/test.sh\n"))],
             "audit", "--root"),
        case("ci_gate none, gate doesn't read the lever",
             MONO + [write(".github/workflows/ci-gate.yml",
                           GATE_WORKFLOW.replace("ci_gate", "something_else")),
                     write(".github/workflows/lint.yml", gated_workflow())],
             "audit", "--root"),
        case("package ci_gate none with workflow naming it",
             MONO + [file_set("apps/mobile", "ci_gate", "none"),
                     write(".github/workflows/ci.yml",
                           PUSH_WORKFLOW + "      - run: make -C apps/mobile\n")],
             "audit"),
        case("review apply + parallel at root",
             MONO + [levers("set", "code_review", "apply"),
                     levers("set", "code_review_concurrency", "parallel")],
             "audit", "--root"),
        case("review advisory + parallel is fine",
             MONO + [levers("set", "code_review", "advisory"),
                     levers("set", "code_review_concurrency", "parallel")],
             "audit", "--root"),
        case("review apply + parallel in package",
             MONO + [levers("set", "code_review", "apply", "--at", "apps/mobile"),
                     levers("set", "code_review_concurrency", "parallel", "--at", "apps/mobile")],
             "audit"),
        case("stage override mismatch",
             SINGLE + [levers("set", "code_review", "none")] + COMMIT, "audit"),
        case("stage override mismatch strict",
             SINGLE + [levers("set", "settle_up", "gate")] + COMMIT, "audit", "--strict"),
        case("stage override mismatch in package",
             MONO + [levers("set", "code_review", "none")], "audit"),
        case("breadcrumbs on with pre-commit hook",
             SINGLE + [levers("set", "agent_breadcrumb_commits", "on"), {"pre_commit_hook": True}],
             "audit"),
        case("breadcrumbs off with pre-commit hook",
             SINGLE + [levers("set", "agent_breadcrumb_commits", "off"), {"pre_commit_hook": True}],
             "audit"),
        case("solo with two authors",
             SINGLE + [levers("set", "team_mode", "solo")] + COMMIT + [
                 write("b.txt", "b"), {"git": ["add", "-A"]},
                 {"git": ["commit", "-q", "-m", "b"], "env": {"GIT_AUTHOR_EMAIL": "other@example.com"}},
             ], "audit"),
        case("pre_launch package with an old v1 tag",
             MONO + [levers("set", "lifecycle_stage", "pre_launch", "--at", "apps/mobile")]
             + COMMIT + [{"git": ["tag", "-a", "mobile-v1.0.0", "-m", "v1"], "env": OLD}],
             "audit"),
        case("semver package with a non-semver tag",
             MONO + [levers("set", "lifecycle_stage", "post_launch", "--at", "apps/mobile")]
             + COMMIT + [{"git": ["tag", "-a", "mobile-v2.1", "-m", "v2"]}],
             "audit"),
        case("no root file", [], "audit"),
        case(".config at root and package",
             MONO + [{"move_to_config": "."}, {"move_to_config": "apps/mobile"},
                     levers("set", "release_model", "continuous", "--at", "apps/mobile"),
                     levers("set", "release_cadence", "milestone", "--at", "apps/mobile")],
             "audit"),
        case("both files at root", SINGLE + [{"copy_to_config": "."}], "audit"),
    ]
    return groups


# ---------------------------------------------------------------------------
# Running and normalizing
# ---------------------------------------------------------------------------


def normalize(text: str, repo: Path, raw: Path) -> str:
    for p in sorted({str(repo), str(raw)}, key=len, reverse=True):
        text = text.replace(p, "<repo>")
    text = text.replace(str(REPO), "<levers>")
    text = re.sub(r"\(\d+d old\)", "(<N>d old)", text)
    return text


def run_case(c: dict) -> dict:
    raw = Path(tempfile.mkdtemp(prefix="levers-ref-"))
    repo = raw.resolve()
    try:
        if c["git"]:
            subprocess.run(["git", "init", "-q"], cwd=repo, check=True, env=_git_env(repo))
        for step in c["setup"]:
            apply_step(repo, step)
        cwd = repo / c["cwd"]
        cwd.mkdir(parents=True, exist_ok=True)
        r = subprocess.run([str(LEVERS), *c["args"]], cwd=cwd, capture_output=True, text=True,
                           stdin=subprocess.DEVNULL, env=_git_env(repo))
        result = {"exit": r.returncode}
        stdout = normalize(r.stdout, repo, raw)
        if "json" in c["args"] and r.returncode == 0:
            result["stdout_json"] = json.loads(stdout)
        else:
            result["stdout"] = stdout
        result["stderr"] = normalize(r.stderr, repo, raw)
        return {**c, **result}
    finally:
        shutil.rmtree(raw, ignore_errors=True)


def main() -> int:
    check = "--check" in sys.argv[1:]
    failed = 0
    for group, group_cases in cases().items():
        recorded = [run_case(c) for c in group_cases]
        path = HERE / f"{group}.json"
        text = json.dumps({"group": group, "cases": recorded}, indent=2, ensure_ascii=False) + "\n"
        if check:
            if not path.is_file() or path.read_text() != text:
                print(f"✗ {path.name} differs from a fresh recording")
                failed += 1
            else:
                print(f"✓ {path.name} ({len(recorded)} cases)")
        else:
            path.write_text(text)
            print(f"wrote {path.relative_to(REPO)} ({len(recorded)} cases)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
