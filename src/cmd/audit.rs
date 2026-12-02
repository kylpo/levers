//! `levers audit`: drift between declared lever values and what the repo shows.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cmd::die;
use crate::discovery::{
    cwd, discover_packages, find_repo_root, levers_file_in, resolve, with_yaml_hint,
};
use crate::doc::{self, Table};
use crate::output::plain;
use crate::resolve::{matches, to_toml};
use crate::schema::Schema;

/// (context, message): the context is `root` or the package's relative path.
type Warning = (String, String);

pub fn run(path: Option<&Path>, root_only: bool, package: Option<&Path>, strict: bool) -> ExitCode {
    if root_only && package.is_some() {
        return die("--root and --package are mutually exclusive", 2);
    }
    let target = resolve(&path.map(Path::to_path_buf).unwrap_or_else(cwd));
    let result = if let Some(package) = package {
        let pkg_dir = resolve(package);
        match find_repo_root(&pkg_dir) {
            Some(repo_root) => audit_package(&repo_root, &pkg_dir),
            None => {
                return die(
                    format_args!("{} is not inside a git repository", pkg_dir.display()),
                    2,
                );
            }
        }
    } else if root_only {
        audit_root(&target)
    } else {
        audit_root(&target).and_then(|mut w| {
            for pkg_dir in discover_packages(&target) {
                w.extend(audit_package(&target, &pkg_dir)?);
            }
            Ok(w)
        })
    };
    let warnings = match result {
        Ok(w) => w,
        Err(code) => return code,
    };

    for (ctx, msg) in &warnings {
        println!("⚠ drift ({ctx}): {msg}");
    }
    if warnings.is_empty() {
        println!("levers audit: no drift detected");
        return ExitCode::SUCCESS;
    }
    println!("levers audit: {} drift warning(s)", warnings.len());
    if strict {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// Load a folder's levers file for auditing. `Err` is already reported.
fn load_levers(folder: &Path) -> Result<(PathBuf, Table), ExitCode> {
    let file = levers_file_in(folder).map_err(|e| die(e, 2))?;
    if !file.is_file() {
        return Err(die(
            with_yaml_hint(format!("{} not found", file.display()), folder),
            2,
        ));
    }
    let data = doc::load(&file)
        .map_err(|e| die(format_args!("failed to parse {}: {e}", file.display()), 2))?;
    Ok((file, data))
}

fn text<'a>(data: &'a Table, key: &str) -> Option<&'a str> {
    data.get(key).and_then(toml::Value::as_str)
}

const REVIEW_CONTENTION: &str = "declared `code_review: apply` with `code_review_concurrency: parallel` \
— reviewers writing to the same files concurrently can produce conflicting edits; flip concurrency to \
`series`, or switch code_review to `advisory` (findings surfaced as comments, no write contention).";

const BREADCRUMB_HOOK: &str = "declared `agent_breadcrumb_commits: on` with an executable \
`.git/hooks/pre-commit` installed — reviewer breadcrumb commits run through that hook and can abort, \
breaking review flows; flip `agent_breadcrumb_commits` to `off`, or have the hook short-circuit on \
agent-authored commits.";

/// Checks that apply to the root file and to package files alike.
fn shared_checks(ctx: &str, data: &Table, repo_root: &Path, out: &mut Vec<Warning>) {
    if text(data, "code_review") == Some("apply")
        && text(data, "code_review_concurrency") == Some("parallel")
    {
        out.push((ctx.into(), REVIEW_CONTENTION.into()));
    }
    if text(data, "agent_breadcrumb_commits") == Some("on") && pre_commit_hook_active(repo_root) {
        out.push((ctx.into(), BREADCRUMB_HOOK.into()));
    }
}

fn audit_root(repo_root: &Path) -> Result<Vec<Warning>, ExitCode> {
    let (_, data) = load_levers(repo_root)?;
    let mut out = Vec::new();

    if text(&data, "team_mode") == Some("solo")
        && let Some(log) = git(repo_root, &["log", "--since=90 days ago", "--format=%ae"])
    {
        let authors: BTreeSet<&str> = log.lines().filter(|l| !l.is_empty()).collect();
        if authors.len() > 1 {
            out.push((
                "root".into(),
                format!(
                    "declared `team_mode: solo`, observed {} unique authors in the last 90 days — flip to \
                     small_team/large_team, or say why in the commit that sets it.",
                    authors.len()
                ),
            ));
        }
    }

    if text(&data, "ci_gate") == Some("none")
        && let Some(wf) = workflows_dir(repo_root)
        && workflows_have_push_or_pr(&wf)
    {
        out.push((
            "root".into(),
            "declared `ci_gate: none`, observed push/pull_request workflows under .github/workflows — \
             if CI actually gates merges, flip ci_gate (or override per-package)."
                .into(),
        ));
    }

    shared_checks("root", &data, repo_root, &mut out);
    out.extend(stage_override_warnings(&data, Schema::get(), "root"));
    Ok(out)
}

fn audit_package(repo_root: &Path, pkg_dir: &Path) -> Result<Vec<Warning>, ExitCode> {
    let (_, data) = load_levers(pkg_dir)?;
    let mut out = Vec::new();
    let rel = resolve(pkg_dir)
        .strip_prefix(resolve(repo_root))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| pkg_dir.display().to_string());
    let basename = pkg_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let pkg_tags = package_tags(repo_root, &basename);

    if let Some(stage @ ("pre_launch" | "prototype")) = text(&data, "lifecycle_stage") {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        for (ts, name) in &pkg_tags {
            let ver = name.rsplit('v').next().unwrap_or("");
            let major = ver.split('.').next().unwrap_or("");
            let released = !major.is_empty()
                && major.chars().all(|c| c.is_ascii_digit())
                && major.parse::<u64>().is_ok_and(|m| m >= 1);
            let age_days = (now - ts).div_euclid(86400);
            if released && age_days > 30 {
                out.push((
                    rel.clone(),
                    format!(
                        "declared `lifecycle_stage: {stage}`, observed `{name}` ({age_days}d old) — is {rel} actually post_launch?"
                    ),
                ));
                break;
            }
        }
    }

    if text(&data, "versioning") == Some("semver")
        && let Some((_, latest)) = pkg_tags.last()
    {
        let tail = latest.rsplit('v').next().unwrap_or("");
        if !is_semver(tail) {
            out.push((
                rel.clone(),
                format!("declared `versioning: semver`, latest package tag '{latest}' is not semver-shaped."),
            ));
        }
    }

    if text(&data, "ci_gate") == Some("none")
        && let Some(wf) = workflows_dir(repo_root)
        && workflows_have_push_or_pr(&wf)
        && workflows_mention(&wf, &[&rel, &format!("{basename}/")])
    {
        out.push((
            rel.clone(),
            format!(
                "declared `ci_gate: none`, observed a workflow referencing '{rel}' or '{basename}/' — \
                 if CI gates merges for this package, update the override."
            ),
        ));
    }

    if text(&data, "release_model") == Some("continuous")
        && text(&data, "release_cadence") == Some("milestone")
    {
        out.push((
            rel.clone(),
            "declared `release_model: continuous` but `release_cadence: milestone` — these contradict.".into(),
        ));
    }

    shared_checks(&rel, &data, repo_root, &mut out);

    // The safety levers are repo-scoped and lifecycle_stage package-scoped, so
    // compare against the root + package view.
    let mut effective = match levers_file_in(repo_root) {
        Ok(f) if f.is_file() => doc::load(&f).unwrap_or_default(),
        Ok(_) => Table::new(),
        Err(e) => return Err(die(e, 2)),
    };
    for (k, v) in &data {
        effective.insert(k.clone(), v.clone());
    }
    out.extend(stage_override_warnings(&effective, Schema::get(), &rel));
    Ok(out)
}

/// A safety lever whose explicit value differs from its lifecycle_stage default.
fn stage_override_warnings(effective: &Table, schema: &Schema, ctx: &str) -> Vec<Warning> {
    let Some(stage) = text(effective, "lifecycle_stage") else {
        return Vec::new();
    };
    let Some(profile) = schema.stage_profiles.get(stage) else {
        return Vec::new();
    };
    profile
        .iter()
        .filter_map(|(key, default)| {
            let declared = effective.get(key)?;
            (!matches(declared, default)).then(|| {
                (
                    ctx.to_string(),
                    format!(
                        "declared `{key}: {}` diverges from the `{stage}` stage default `{}` — explicit values \
                         always win, so this is intentional drift; align it, or say why in the commit that sets it.",
                        plain(declared),
                        plain(&to_toml(default))
                    ),
                )
            })
        })
        .collect()
}

/// `git -C repo args…`: trimmed stdout, or `None` when git fails or is missing.
fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The package's tags (`<pkg>-v…` or `<pkg>/v…`), oldest first, with their
/// creation time.
fn package_tags(repo_root: &Path, basename: &str) -> Vec<(i64, String)> {
    let Some(out) = git(
        repo_root,
        &[
            "for-each-ref",
            "--sort=creatordate",
            "--format=%(creatordate:unix) %(refname:short)",
            "refs/tags/*",
        ],
    ) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let (ts, name) = line.split_once(char::is_whitespace)?;
            let ts = ts.parse::<i64>().ok()?;
            let name = name.trim();
            let ours = name.starts_with(&format!("{basename}-v"))
                || name.starts_with(&format!("{basename}/v"));
            ours.then(|| (ts, name.to_string()))
        })
        .collect()
}

/// `MAJOR.MINOR.PATCH` with optional `-prerelease` and `+build` parts.
pub fn is_semver(s: &str) -> bool {
    let (rest, build) = match s.split_once('+') {
        Some((r, b)) => (r, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match rest.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (rest, None),
    };
    let ident = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && pre.is_none_or(ident)
        && build.is_none_or(ident)
}

fn workflows_dir(repo_root: &Path) -> Option<PathBuf> {
    let d = repo_root.join(".github").join("workflows");
    d.is_dir().then_some(d)
}

/// Workflow files under `dir`, recursively: names ending `.y…ml`.
fn workflow_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.starts_with('y') && e.ends_with("ml"))
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Whether some workflow triggers on push or pull_request and isn't gated
/// behind the ci_gate lever.
fn workflows_have_push_or_pr(dir: &Path) -> bool {
    workflow_files(dir).iter().any(|f| {
        let Ok(content) = fs::read_to_string(f) else {
            return false;
        };
        let triggers = content.lines().any(|line| {
            let t = line.trim_start();
            ["push", "pull_request"].iter().any(|w| {
                t.strip_prefix(w)
                    .is_some_and(|r| r.trim_start().starts_with(':'))
            })
        });
        triggers && !workflow_gated_by_lever(f, dir)
    })
}

/// Whether a workflow runs only behind the ci_gate lever: a job calls a local
/// reusable workflow that reads `ci_gate`, and every other job's `if:` reads
/// that job's `needs` output.
///
/// GitHub workflows are YAML, so this is the one place levers parses YAML.
fn workflow_gated_by_lever(path: &Path, dir: &Path) -> bool {
    use saphyr::{LoadableYamlNode, YamlOwned};
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(docs) = YamlOwned::load_from_str(&text) else {
        return false;
    };
    let Some(jobs) = docs
        .first()
        .and_then(|d| d.as_mapping_get("jobs"))
        .and_then(YamlOwned::as_mapping)
    else {
        return false;
    };
    let field = |job: &YamlOwned, key: &str| -> Option<String> {
        job.as_mapping_get(key)
            .and_then(|v| v.as_str().map(String::from))
    };
    let mut gates: Vec<String> = Vec::new();
    for (name, job) in jobs {
        let (Some(name), Some(uses)) = (name.as_str(), field(job, "uses")) else {
            continue;
        };
        if let Some(rest) = uses.strip_prefix("./.github/workflows/")
            && fs::read_to_string(dir.join(rest)).is_ok_and(|t| t.contains("ci_gate"))
        {
            gates.push(name.to_string());
        }
    }
    if gates.is_empty() {
        return false;
    }
    jobs.iter().all(|(name, job)| {
        if name.as_str().is_some_and(|n| gates.iter().any(|g| g == n)) {
            return true;
        }
        let condition = field(job, "if").unwrap_or_default();
        gates
            .iter()
            .any(|g| condition.contains(&format!("needs.{g}.outputs")))
    })
}

fn workflows_mention(dir: &Path, needles: &[&str]) -> bool {
    workflow_files(dir)
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .any(|content| needles.iter().any(|n| content.contains(n)))
}

/// Whether a real (not `.sample`) pre-commit hook is installed and executable.
fn pre_commit_hook_active(repo_root: &Path) -> bool {
    let hook = repo_root.join(".git").join("hooks").join("pre-commit");
    let Ok(meta) = fs::metadata(&hook) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_shapes() {
        for ok in [
            "1.2.3",
            "0.0.1",
            "1.2.3-rc.1",
            "1.2.3+build.5",
            "1.2.3-beta+exp.sha.5114f85",
        ] {
            assert!(is_semver(ok), "{ok}");
        }
        for bad in ["1.2", "1.2.3.4", "v1.2.3", "1.2.x", "1.2.3-", "", "1..3"] {
            assert!(!is_semver(bad), "{bad}");
        }
    }
}
